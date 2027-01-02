//! Minimal Minecraft Java Edition Server List Ping (status) client.
//!
//! See <https://wiki.vg/Server_List_Ping>: the client sends a handshake with
//! `next state = 1`, followed by a status request, and reads a JSON status
//! response from the server.
//!
//! The implementation is intentionally small: it only implements the status
//! exchange needed to read `version` (`name` and `protocol`),
//! `players.online` and `players.max`, without login, compression, legacy
//! (< 1.7) pings, or DNS SRV lookups.

use std::io;

use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Protocol version sent in the handshake. Status pings are answered regardless
/// of the version, so any recent value works.
const HANDSHAKE_PROTOCOL_VERSION: i32 = 47;

/// Upper bound for a single incoming packet. Status responses are normally a
/// few kilobytes (mostly favicon and player sample), so 1 MiB is generous and
/// prevents a malicious or broken server from making us allocate unbounded
/// memory from a forged length prefix.
const MAX_PACKET_SIZE: usize = 1024 * 1024;

/// A Minecraft VarInt uses at most 5 bytes (5 * 7 bits = 35 bits). Reading more
/// means the stream is not speaking the protocol, so we fail instead of looping.
const MAX_VARINT_BYTES: usize = 5;

/// Player counts parsed from a status response.
///
/// Both fields are `u32` because the protocol represents them as non-negative
/// integers and negative values from broken servers are treated as "unknown".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MinecraftServerPlayers {
    pub online: u32,
    pub max: u32,
}

/// Game version reported by the server in the `version` object of a status
/// response.
///
/// `name` is the human-readable version string shown in the client (for
/// example `"Paper 1.20.4"` or `"1.21.1"`). `protocol` is the network protocol
/// number used for compatibility checks; it is optional because some servers
/// omit or report an unusable value for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MinecraftServerVersion {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
}

/// Status details extracted from a Server List Ping response.
///
/// Each field is optional because different server implementations and proxies
/// may omit parts of the response. An empty value means the server accepted the
/// TCP connection but did not provide the corresponding status information.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerStatusInfo {
    pub version: Option<MinecraftServerVersion>,
    pub players: Option<MinecraftServerPlayers>,
}

/// Queries a connected Minecraft server for its status and returns the version
/// and player counts from the response, when the server included them.
///
/// The stream is expected to be freshly connected. This function sends the
/// handshake and status request, reads exactly one response packet, and parses
/// its JSON body. It does not apply a timeout: the caller wraps the future in
/// `tokio::time::timeout` so the same deadline can also cover connection setup
/// or be changed per deployment.
///
/// Returns `Ok(ServerStatusInfo::default())` (both fields `None`) when the
/// server answered correctly but omitted or malformed the `version`/`players`
/// objects; returns `Err` for transport failures and protocol violations so the
/// caller can log them separately.
pub async fn query_status(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
) -> io::Result<ServerStatusInfo> {
    // Send both client packets in one write to avoid an extra syscall and to
    // make the request arrive as a single TCP segment for most servers.
    stream.write_all(&build_status_request(host, port)).await?;
    stream.flush().await?;

    // Every Minecraft packet starts with a VarInt length prefix. Reject
    // negative or oversized lengths before allocating the read buffer.
    let length = read_varint(stream).await?;
    if length < 0 || length as usize > MAX_PACKET_SIZE {
        return Err(invalid_data("invalid status response length"));
    }

    // Read the packet body now that its size is known and bounded.
    let mut packet = vec![0u8; length as usize];
    stream.read_exact(&mut packet).await?;

    // The body starts with the packet ID. Status Response is always 0x00; any
    // other ID means this is not the packet we asked for.
    let mut cursor = packet.as_slice();
    let packet_id = read_varint_from_slice(&mut cursor)?;
    if packet_id != 0x00 {
        return Err(invalid_data("expected status response packet"));
    }

    // The response payload is a single String: a VarInt byte length followed by
    // UTF-8 JSON. Check the length against the remaining bytes to reject
    // truncated or malformed packets instead of panicking on a slice range.
    let json_length = read_varint_from_slice(&mut cursor)?;
    if json_length < 0 || json_length as usize > cursor.len() {
        return Err(invalid_data("invalid status response length"));
    }

    // Parse without a strict schema: servers and mods add extra fields, and we
    // only care about a small part of the response. `Value` keeps unknown
    // fields harmless while still validating that the body is valid JSON.
    let response: serde_json::Value = serde_json::from_slice(&cursor[..json_length as usize])
        .map_err(|error| invalid_data(format!("invalid status response JSON: {error}")))?;

    // Extract both pieces independently: a broken `version` must not hide
    // valid player counts (and vice versa), so each parser returns `None` on
    // its own and the status check still succeeds.
    Ok(ServerStatusInfo {
        version: parse_version(&response),
        players: parse_players(&response),
    })
}

/// Extracts the game version from a parsed status JSON:
/// `{"version":{"name":"Paper 1.20.4","protocol":765}}`.
///
/// Returns `None` when the `version` object or its `name` string is missing,
/// since a version without a readable name is not useful to API consumers. The
/// numeric `protocol` field is parsed independently; an absent or out-of-range
/// value simply makes the field `None` while keeping the version name.
fn parse_version(response: &serde_json::Value) -> Option<MinecraftServerVersion> {
    // Both the object and a string name are required for a usable version.
    let version = response.get("version")?;
    let name = version.get("name")?.as_str()?.to_owned();

    // Protocol is optional and lenient: only keep it if it is a non-negative
    // integer that fits into `u32`; otherwise expose `None` for this field.
    let protocol = version
        .get("protocol")
        .and_then(serde_json::Value::as_u64)
        .and_then(|protocol| u32::try_from(protocol).ok());

    Some(MinecraftServerVersion { name, protocol })
}

/// Extracts `players.online` and `players.max` from a parsed status JSON.
///
/// Returns `None` if either field is missing, not an unsigned integer, or does
/// not fit into `u32`. Being lenient here lets a server that only returns a
/// MOTD still be reported as online without player counts, instead of failing
/// the whole status check.
fn parse_players(response: &serde_json::Value) -> Option<MinecraftServerPlayers> {
    // `?` short-circuits to `None` for any missing or wrong-typed field.
    let players = response.get("players")?;
    let online = u32::try_from(players.get("online")?.as_u64()?).ok()?;
    let max = u32::try_from(players.get("max")?.as_u64()?).ok()?;
    Some(MinecraftServerPlayers { online, max })
}

/// Builds the bytes for the Handshake + Status Request exchange.
///
/// The result is a complete byte stream ready to be written to the socket:
/// first the handshake packet that announces the status next state, then the
/// empty status request packet that asks the server to send its status.
fn build_status_request(host: &str, port: u16) -> Vec<u8> {
    // Handshake payload:
    //   protocol version (VarInt)
    //   server address   (String: VarInt length + UTF-8)
    //   server port      (Unsigned Short, big-endian)
    //   next state       (VarInt, 1 = status)
    let mut handshake = Vec::new();
    write_varint(HANDSHAKE_PROTOCOL_VERSION, &mut handshake);
    write_string(host, &mut handshake);
    handshake.extend_from_slice(&port.to_be_bytes());
    write_varint(1, &mut handshake); // next state: status

    // Wrap the handshake in a packet with ID 0x00, then append the status
    // request packet (ID 0x00, empty payload). The length prefix is added by
    // `encode_packet`.
    let mut request = encode_packet(0x00, &handshake);
    request.extend_from_slice(&encode_packet(0x00, &[]));
    request
}

/// Wraps a packet ID and payload into the wire format:
/// `[body length VarInt][packet ID VarInt][payload bytes]`.
fn encode_packet(packet_id: i32, payload: &[u8]) -> Vec<u8> {
    // Build the body first because its length must be written before it.
    let mut body = Vec::with_capacity(payload.len() + MAX_VARINT_BYTES);
    write_varint(packet_id, &mut body);
    body.extend_from_slice(payload);

    // Then prefix the body with its VarInt length to produce the final packet.
    let mut packet = Vec::with_capacity(body.len() + MAX_VARINT_BYTES);
    write_varint(body.len() as i32, &mut packet);
    packet.extend_from_slice(&body);
    packet
}

/// Writes a protocol String: its byte length as a VarInt followed by UTF-8 bytes.
fn write_string(value: &str, out: &mut Vec<u8>) {
    write_varint(value.len() as i32, out);
    out.extend_from_slice(value.as_bytes());
}

/// Encodes a signed 32-bit integer as a Minecraft VarInt.
///
/// Minecraft VarInts are little-endian groups of 7 bits, with the high bit set
/// on every byte except the last one. The value is treated as an unsigned bit
/// pattern so negative numbers use the same two's-complement encoding as the
/// Java implementation.
fn write_varint(value: i32, out: &mut Vec<u8>) {
    // Work on the unsigned bit pattern to shift without sign extension.
    let mut value = value as u32;
    loop {
        // If no bits remain above the lowest 7, this is the final byte.
        if value & !0x7F == 0 {
            out.push(value as u8);
            return;
        }
        // Emit the low 7 bits with the continuation bit set, then drop them.
        out.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

/// Reads a Minecraft VarInt from an async stream.
///
/// Reads one byte at a time until a byte without the continuation bit arrives.
/// Fails with `InvalidData` if more than 5 bytes are read, which guards against
/// a stalled or non-protocol peer sending continuation bytes forever.
async fn read_varint<R: AsyncRead + Unpin>(reader: &mut R) -> io::Result<i32> {
    let mut result = 0u32;
    for index in 0..MAX_VARINT_BYTES {
        // Reading one byte at a time is fine here: the stream is buffered by
        // the OS and this is only used for the packet length prefix.
        let byte = reader.read_u8().await?;
        // Place this byte's 7 payload bits at its position in the result.
        result |= u32::from(byte & 0x7F) << (index * 7);
        // No continuation bit means this was the last byte.
        if byte & 0x80 == 0 {
            return Ok(result as i32);
        }
    }
    Err(invalid_data("VarInt is too long"))
}

/// Reads a Minecraft VarInt from an in-memory slice, advancing the cursor past
/// the bytes it consumed.
///
/// Used for fields inside an already-read packet, so it returns an error on
/// unexpected end of input instead of awaiting more data.
fn read_varint_from_slice(cursor: &mut &[u8]) -> io::Result<i32> {
    let mut result = 0u32;
    for index in 0..MAX_VARINT_BYTES {
        // Take the next byte and shrink the cursor; fail on truncation.
        let (&byte, rest) = cursor
            .split_first()
            .ok_or_else(|| invalid_data("unexpected end of packet"))?;
        *cursor = rest;
        // Assemble the 7 payload bits at their position in the result.
        result |= u32::from(byte & 0x7F) << (index * 7);
        // Stop once the continuation bit is clear.
        if byte & 0x80 == 0 {
            return Ok(result as i32);
        }
    }
    Err(invalid_data("VarInt is too long"))
}

/// Builds an `InvalidData` I/O error with a descriptive message.
///
/// All protocol-level problems are reported as I/O errors so callers can treat
/// transport and parsing failures uniformly when deciding that player counts
/// are unavailable.
fn invalid_data(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Test helper: accepts connections and answers each valid status request with
/// the given JSON string, mimicking a Minecraft server for protocol tests.
///
/// Runs in a background task and handles connections in a loop so tests can
/// rebuild the status index more than once against the same listener. Drop or
/// abort the returned handle to stop it and release the port.
#[cfg(test)]
pub(crate) fn spawn_status_responder(
    listener: tokio::net::TcpListener,
    response: &'static str,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Handle every incoming connection sequentially; tests only open one at
        // a time and sequential handling keeps the helper simple.
        while let Ok((mut stream, _)) = listener.accept().await {
            // Consume the handshake and status request packets the client sends
            // before replying; without reading them the client's write could
            // still succeed, but this verifies our packet framing is readable.
            let handshake = read_packet(&mut stream).await;
            let request = read_packet(&mut stream).await;
            if handshake.is_err() || request.is_err() {
                continue;
            }

            // Build a Status Response packet: ID 0x00 and a String payload
            // containing the JSON status.
            let mut payload = Vec::new();
            write_string(response, &mut payload);
            let packet = encode_packet(0x00, &payload);

            // Best-effort reply and close; errors are ignored because a client
            // may disconnect early in negative tests.
            let _ = stream.write_all(&packet).await;
            let _ = stream.shutdown().await;
        }
    })
}

/// Test helper: reads one length-prefixed packet from a stream.
///
/// Mirrors the framing logic of `query_status` so the fake server validates and
/// consumes the same packet structure the real client sends.
#[cfg(test)]
async fn read_packet(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    // Read and bound-check the VarInt length prefix before allocating.
    let length = read_varint(stream).await?;
    if length < 0 || length as usize > MAX_PACKET_SIZE {
        return Err(invalid_data("invalid packet length"));
    }
    // Read exactly the packet body.
    let mut packet = vec![0u8; length as usize];
    stream.read_exact(&mut packet).await?;
    Ok(packet)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that VarInt encoding and the slice decoder are inverses and that
    /// the decoder consumes the whole buffer for all boundary values.
    #[test]
    fn varint_round_trips_through_slice_reader() {
        for value in [0, 1, 127, 128, 255, 300, 25565, i32::MAX] {
            // Encode the value into a fresh buffer.
            let mut encoded = Vec::new();
            write_varint(value, &mut encoded);
            // Decode it back and check both the value and cursor position.
            let mut cursor = encoded.as_slice();
            assert_eq!(read_varint_from_slice(&mut cursor).unwrap(), value);
            assert!(cursor.is_empty());
        }
    }

    /// Checks the exact two-byte wire encoding of 300 against the protocol spec.
    #[test]
    fn encodes_varint_like_minecraft_protocol() {
        let mut out = Vec::new();
        write_varint(300, &mut out);
        assert_eq!(out, [0xAC, 0x02]);
    }

    /// Checks the full handshake + status request byte sequence for a known
    /// host and port, including every length prefix and field order.
    #[test]
    fn builds_handshake_and_status_request() {
        let request = build_status_request("localhost", 25565);
        let expected = vec![
            0x0F, // handshake packet length: 1 id + 1 version + 1 string len + 9 host + 2 port + 1 state
            0x00, // handshake packet id
            0x2F, // protocol version 47
            0x09, // host length
            b'l', b'o', b'c', b'a', b'l', b'h', b'o', b's', b't', 0x63,
            0xDD, // port 25565, big-endian
            0x01, // next state: status
            0x01, // status request packet length
            0x00, // status request packet id
        ];
        assert_eq!(request, expected);
    }

    /// Runs a full exchange against the fake responder and checks that both
    /// version and player counts from the JSON response are parsed correctly.
    #[tokio::test]
    async fn parses_version_and_player_counts_from_status_response() {
        // Start a fake server on an ephemeral port and remember the port.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let responder = spawn_status_responder(
            listener,
            r#"{"version":{"name":"Paper 1.20.4","protocol":765},"players":{"max":20,"online":7,"sample":[]},"description":{"text":"Test"}}"#,
        );

        // Act as a client: connect and run the status query.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let status = query_status(&mut stream, "127.0.0.1", port).await.unwrap();
        assert_eq!(
            status,
            ServerStatusInfo {
                version: Some(MinecraftServerVersion {
                    name: "Paper 1.20.4".to_owned(),
                    protocol: Some(765),
                }),
                players: Some(MinecraftServerPlayers { online: 7, max: 20 }),
            }
        );

        // Stop the responder task so the test port is released promptly.
        responder.abort();
    }

    /// Verifies that a valid status response without `players`/`version`
    /// objects still succeeds and simply returns default (empty) info.
    #[tokio::test]
    async fn returns_empty_info_when_status_has_no_players_or_version() {
        // Start a responder whose JSON omits both objects entirely.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let responder = spawn_status_responder(listener, r#"{"description":{"text":"Test"}}"#);

        // Query it and expect no version or player counts rather than an error.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let status = query_status(&mut stream, "127.0.0.1", port).await.unwrap();
        assert_eq!(status, ServerStatusInfo::default());

        responder.abort();
    }

    /// Verifies that negative player counts are rejected as unavailable instead
    /// of wrapping around or failing the whole status check.
    #[tokio::test]
    async fn rejects_negative_player_counts() {
        // Start a responder that returns a negative online count.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let responder = spawn_status_responder(listener, r#"{"players":{"online":-1,"max":20}}"#);

        // `u32::try_from` fails and `parse_players` turns that into `None`.
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let status = query_status(&mut stream, "127.0.0.1", port).await.unwrap();
        assert_eq!(status.players, None);

        responder.abort();
    }

    /// Verifies that a version without a protocol number still exposes the
    /// name, and that a missing name makes the version unavailable.
    #[tokio::test]
    async fn parses_version_leniently_when_protocol_or_name_is_missing() {
        // Version with a name but no protocol field.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let responder = spawn_status_responder(listener, r#"{"version":{"name":"Vanilla 1.21"}}"#);

        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let status = query_status(&mut stream, "127.0.0.1", port).await.unwrap();
        assert_eq!(
            status.version,
            Some(MinecraftServerVersion {
                name: "Vanilla 1.21".to_owned(),
                protocol: None,
            })
        );
        responder.abort();

        // Version object without a name is not usable, so it becomes None.
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let responder = spawn_status_responder(listener, r#"{"version":{"protocol":765}}"#);

        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let status = query_status(&mut stream, "127.0.0.1", port).await.unwrap();
        assert_eq!(status.version, None);
        responder.abort();
    }
}
