use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::time;
use tracing::{debug, error, info, warn};

use mgdsl_discord_roles::{DiscordRolesFilterMethod, FilterError, MgdslDiscordRoles};
use serenity::{
    http::Http,
    model::{
        guild::Role,
        id::{GuildId, RoleId},
    },
};
use tokio::sync::Mutex;

/// The configured server name, such as `mgds`.
pub type GuildName = String;
pub type CategoryName = String;
pub type RolesIndex = HashMap<RoleId, Role>;
pub type GuildRolesIndex = HashMap<CategoryName, RolesIndex>;
pub type GuildBuildConfig = HashMap<CategoryName, DiscordRolesFilterMethod>;

pub trait DiscordRolesServiceInfoProvider {
    /// Returns all exist guilds names in index.
    fn guilds(&self) -> Vec<GuildName>;
    /// Returns all guild roles categories in index.
    fn guild_role_categories(&self, guild_name: &str) -> Vec<CategoryName>;
    /// Returns all roles in one category of one guild from index.
    fn guild_role_categories_roles(&self, guild_name: &str, category_name: &str) -> Vec<Role>;
}

pub trait DiscordRolesServiceInternal {
    /// Fetches each guild's roles once and publishes the new index after all guilds
    /// have been fetched and filtered. A failed refresh leaves the previous index available.
    fn rebuild_roles_info(&self) -> impl Future<Output = Result<(), FilterError>> + Send;

    fn start_thread_for_rebuild_index(self: Arc<Self>);
}

pub struct GuildRoles {
    guild_id: GuildId,
    filter: MgdslDiscordRoles,
}

impl GuildRoles {
    pub fn new(guild_id: GuildId, categories: GuildBuildConfig) -> Self {
        Self {
            guild_id,
            filter: MgdslDiscordRoles::new(guild_id, categories),
        }
    }
}

pub struct DiscordRolesService {
    guilds_build_config: HashMap<GuildName, GuildRoles>,
    guilds_roles_index: RwLock<HashMap<GuildName, Arc<GuildRolesIndex>>>,
    rebuild_lock: Mutex<()>,
    serenity: Http,
    check_duration: u64,
}

impl DiscordRolesService {
    pub async fn new(
        guilds_build_config: HashMap<GuildName, GuildRoles>,
        serenity: Http,
        check_duration: u64,
    ) -> Result<Self, Box<FilterError>> {
        let service = Self {
            guilds_build_config,
            guilds_roles_index: RwLock::new(HashMap::new()),
            rebuild_lock: Mutex::new(()),
            serenity,
            check_duration,
        };

        service.rebuild_roles_info().await?;

        Ok(service)
    }

    fn guild_roles(&self, guild_name: &str) -> Option<Arc<GuildRolesIndex>> {
        self.guilds_roles_index
            .read()
            .unwrap()
            .get(guild_name)
            .cloned()
    }
}

impl DiscordRolesServiceInternal for DiscordRolesService {
    async fn rebuild_roles_info(&self) -> Result<(), FilterError> {
        // Hold the lock for the entire rebuild so another rebuild cannot start in parallel.
        let _guard = self.rebuild_lock.lock().await;
        let started = Instant::now();

        // Preallocate the replacement index for all configured guilds to avoid growing it in the loop.
        let mut index = HashMap::with_capacity(self.guilds_build_config.len());

        // Fetch and categorize roles for each configured guild.
        for (guild_name, config) in &self.guilds_build_config {
            // Fetch all roles for the guild through Serenity.
            let roles = config
                .guild_id
                .roles(&self.serenity)
                .await
                .map_err(FilterError::Serenity)?;

            // Filter the roles by the configured categories.
            let categories = config.filter.filter_roles(&roles).inspect_err(|err| {
                warn!(%guild_name, guild_id = %config.guild_id, error = %err, "Failed to filter Discord roles");
            })?;

            // Index the roles in each category by role ID.
            let mut guild_index = HashMap::new();

            for (category, roles) in categories {
                let mut roles_index = HashMap::new();

                for role in roles {
                    roles_index.insert(role.id, role);
                }

                guild_index.insert(category, roles_index);
            }

            // Add the guild's role index to the replacement index.
            index.insert(guild_name.clone(), Arc::new(guild_index));
        }

        {
            let mut guard = self.guilds_roles_index.write().unwrap();

            *guard = index;
        }
        debug!(
            guilds = self.guilds_build_config.len(),
            elapsed_ms = started.elapsed().as_millis(),
            "Discord roles index rebuilt"
        );
        Ok(())
    }

    fn start_thread_for_rebuild_index(self: Arc<Self>) {
        let check_duration = self.check_duration;

        tokio::spawn(async move {
            info!(
                interval_seconds = check_duration,
                "Discord roles index rebuild task started"
            );

            let mut interval = time::interval(Duration::from_secs(check_duration));
            loop {
                interval.tick().await;
                if let Err(err) = self.rebuild_roles_info().await {
                    error!(error = %err, "Failed to rebuild Discord roles index; keeping previous index");
                }
            }
        });
    }
}

impl DiscordRolesServiceInfoProvider for DiscordRolesService {
    fn guilds(&self) -> Vec<GuildName> {
        self.guilds_roles_index
            .read()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }

    fn guild_role_categories(&self, guild_name: &str) -> Vec<CategoryName> {
        self.guild_roles(guild_name)
            .map(|guild| guild.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn guild_role_categories_roles(&self, guild_name: &str, category_name: &str) -> Vec<Role> {
        self.guild_roles(guild_name)
            .and_then(|guild| {
                guild
                    .get(category_name)
                    .map(|roles| roles.values().cloned().collect())
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::{Json, Router, extract::Path, routing::get};
    use serenity::http::HttpBuilder;
    use tokio::net::TcpListener;

    use super::*;

    fn role(id: u64, name: &str, position: u16) -> Role {
        let mut role = Role::default();
        role.id = RoleId::new(id);
        role.name = name.to_owned();
        role.position = position;
        role
    }

    #[tokio::test]
    async fn refreshes_all_guilds_and_preserves_the_index_on_filter_error() {
        let remove_separator = Arc::new(AtomicBool::new(false));
        let app = Router::new().route(
            "/api/v10/guilds/{guild_id}/roles",
            get({
                let remove_separator = Arc::clone(&remove_separator);
                move |Path(guild_id): Path<u64>| {
                    let remove_separator = remove_separator.load(Ordering::Relaxed);
                    async move {
                        let roles = match guild_id {
                            1 => vec![role(10, "Game: Minecraft", 2), role(11, "Member", 1)],
                            2 if remove_separator => vec![role(21, "Terraria", 2)],
                            2 => vec![
                                role(20, "Upper", 3),
                                role(21, "Terraria", 2),
                                role(22, "Lower", 1),
                            ],
                            _ => panic!("unexpected guild ID {guild_id}"),
                        };
                        Json(roles)
                    }
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = HttpBuilder::new("test-token")
            .proxy(format!("http://{}", listener.local_addr().unwrap()))
            .ratelimiter_disabled(true)
            .build();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let guilds = HashMap::from([
            (
                "first".to_owned(),
                GuildRoles::new(
                    GuildId::new(1),
                    HashMap::from([(
                        "games".to_owned(),
                        DiscordRolesFilterMethod::Prefix("Game: ".to_owned()),
                    )]),
                ),
            ),
            (
                "second".to_owned(),
                GuildRoles::new(
                    GuildId::new(2),
                    HashMap::from([(
                        "games".to_owned(),
                        DiscordRolesFilterMethod::DivisiveRoles {
                            start_role_id: RoleId::new(20),
                            end_role_id: RoleId::new(22),
                        },
                    )]),
                ),
            ),
        ]);
        let service = DiscordRolesService::new(guilds, http, 1200).await.unwrap();

        let first = service.guild_roles("first").unwrap();
        let second = service.guild_roles("second").unwrap();
        assert_eq!(
            first["games"].keys().copied().collect::<Vec<_>>(),
            [RoleId::new(10)]
        );
        assert_eq!(
            second["games"].keys().copied().collect::<Vec<_>>(),
            [RoleId::new(21)]
        );

        remove_separator.store(true, Ordering::Relaxed);
        assert!(matches!(
            service.rebuild_roles_info().await,
            Err(FilterError::MissingSeparator { .. })
        ));
        assert!(Arc::ptr_eq(&first, &service.guild_roles("first").unwrap()));
        assert!(Arc::ptr_eq(
            &second,
            &service.guild_roles("second").unwrap()
        ));
    }
}
