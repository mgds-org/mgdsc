use std::env;
use std::io::{self, Read};
use std::net::{TcpListener, TcpStream};
use std::process;
use std::thread;

fn handle_client(mut stream: TcpStream) {
    let peer = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "unknown".into());
    println!("[+] connected {peer}");

    let mut buf = [0u8; 1024];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,     // client closed connection
            Ok(_) => {}         // sended data just ignoring
            Err(_) => break,    // error
        }
    }

    println!("[-] disconnected {peer}");
}

fn main() -> io::Result<()> {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "emulator".into());

    let port: u16 = match args.next() {
        Some(arg) => match arg.parse::<u16>() {
            Ok(p) => p,
            Err(_) => {
                eprintln!("Invalid port: {arg} (need number from 0 to 65535)");
                process::exit(1);
            }
        },
        None => {
            eprintln!("Usage: {program} <port>");
            process::exit(1);
        }
    };

    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("Listening on {}", listener.local_addr()?);

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                thread::spawn(move || handle_client(stream));
            }
            Err(e) => eprintln!("Error accept: {e}"),
        }
    }

    Ok(())
}