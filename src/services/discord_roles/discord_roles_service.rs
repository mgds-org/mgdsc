use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use tracing::{debug, warn};

use mgdsl_discord_roles::{DiscordRolesFilterMethod, FilterError, MgdslDiscordRoles};
use serenity::{
    http::Http,
    model::{guild::Role, id::GuildId},
};
use tokio::sync::Mutex;

use crate::scheduler::rebuild_index::rebuild_index_scheduler::{IndexRebuildable, RebuildFuture};

/// The configured server name, such as `mgds`.
pub type GuildName = String;
pub type CategoryName = String;
pub type GuildRolesIndex = HashMap<CategoryName, Arc<[Role]>>;
pub type GuildBuildConfig = HashMap<CategoryName, DiscordRolesFilterMethod>;

pub trait DiscordRolesServiceInfoProvider {
    /// Returns all exist guilds names in index.
    fn guilds(&self) -> Vec<GuildName>;
    /// Returns all guild roles categories in index.
    fn guild_role_categories(&self, guild_name: &str) -> Vec<CategoryName>;
    /// Returns all roles in one category of one guild from index.
    fn guild_role_categories_roles(&self, guild_name: &str, category_name: &str) -> Arc<[Role]>;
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

#[derive(Default)]
struct RolesSnapshot {
    guilds: HashMap<GuildName, Arc<GuildRolesIndex>>,
    refreshed_at: Option<Instant>,
}

pub struct DiscordRolesService {
    guilds_build_config: HashMap<GuildName, GuildRoles>,
    snapshot: RwLock<RolesSnapshot>,
    rebuild_lock: Mutex<()>,
    serenity: Http,
    check_duration: u64,
}

impl DiscordRolesService {
    pub async fn new(
        guilds_build_config: HashMap<GuildName, GuildRoles>,
        serenity: Http,
        check_duration: u64,
    ) -> Self {
        Self {
            guilds_build_config,
            snapshot: RwLock::default(),
            rebuild_lock: Mutex::new(()),
            serenity,
            check_duration,
        }
    }

    fn guild_roles(&self, guild_name: &str) -> Option<Arc<GuildRolesIndex>> {
        self.snapshot
            .read()
            .unwrap()
            .guilds
            .get(guild_name)
            .cloned()
    }

    async fn rebuild_roles_info(&self) -> Result<(), Box<FilterError>> {
        // Hold the lock for the entire rebuild so another rebuild cannot start in parallel.
        let _guard = self.rebuild_lock.lock().await;
        let started = Instant::now();

        let index = self.build_roles_index().await.inspect_err(|_| {
            let refreshed_at = self.snapshot.read().unwrap().refreshed_at;
            warn!(
                ready = refreshed_at.is_some(),
                snapshot_age_seconds = ?refreshed_at.map(|at| at.elapsed().as_secs()),
                "Discord role refresh failed"
            );
        })?;
        let previous = {
            let mut snapshot = self.snapshot.write().unwrap();
            std::mem::replace(
                &mut *snapshot,
                RolesSnapshot {
                    guilds: index,
                    refreshed_at: Some(Instant::now()),
                },
            )
        };
        drop(previous);
        debug!(
            guilds = self.guilds_build_config.len(),
            elapsed_ms = started.elapsed().as_millis(),
            "Discord roles index rebuilt"
        );
        Ok(())
    }

    async fn build_roles_index(
        &self,
    ) -> Result<HashMap<GuildName, Arc<GuildRolesIndex>>, Box<FilterError>> {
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

            let guild_index = categories
                .into_iter()
                .map(|(category, roles)| (category, Arc::from(roles)))
                .collect();
            index.insert(guild_name.clone(), Arc::new(guild_index));
        }
        Ok(index)
    }
}

impl DiscordRolesServiceInfoProvider for DiscordRolesService {
    fn guilds(&self) -> Vec<GuildName> {
        self.snapshot
            .read()
            .unwrap()
            .guilds
            .keys()
            .cloned()
            .collect()
    }

    fn guild_role_categories(&self, guild_name: &str) -> Vec<CategoryName> {
        self.guild_roles(guild_name)
            .map(|guild| guild.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn guild_role_categories_roles(&self, guild_name: &str, category_name: &str) -> Arc<[Role]> {
        self.guild_roles(guild_name)
            .and_then(|guild| guild.get(category_name).cloned())
            .unwrap_or_default()
    }
}

impl IndexRebuildable for DiscordRolesService {
    fn rebuild_index(&self) -> RebuildFuture<'_> {
        Box::pin(async move { self.rebuild_roles_info().await.map_err(Into::into) })
    }

    fn rebuild_index_duration_in_seconds(&self) -> u64 {
        self.check_duration
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::{Json, Router, extract::Path, routing::get};
    use serenity::{http::HttpBuilder, model::id::RoleId};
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
        let remove_separator = Arc::new(AtomicBool::new(true));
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
        let service = DiscordRolesService::new(guilds, http, 1200).await;
        assert!(service.rebuild_index().await.is_err());
        assert!(service.guilds().is_empty());
        assert!(service.snapshot.read().unwrap().refreshed_at.is_none());

        remove_separator.store(false, Ordering::Relaxed);
        service.rebuild_index().await.unwrap();
        let refreshed_at = service.snapshot.read().unwrap().refreshed_at;
        assert!(refreshed_at.is_some());

        let first = service.guild_roles("first").unwrap();
        let second = service.guild_roles("second").unwrap();
        assert_eq!(
            first["games"]
                .iter()
                .map(|role| role.id)
                .collect::<Vec<_>>(),
            [RoleId::new(10)]
        );
        assert_eq!(
            second["games"]
                .iter()
                .map(|role| role.id)
                .collect::<Vec<_>>(),
            [RoleId::new(21)]
        );

        assert!(Arc::ptr_eq(
            &first["games"],
            &service.guild_role_categories_roles("first", "games"),
        ));

        remove_separator.store(true, Ordering::Relaxed);
        assert!(matches!(
            *service.rebuild_roles_info().await.unwrap_err(),
            FilterError::MissingSeparator { .. }
        ));
        assert_eq!(service.snapshot.read().unwrap().refreshed_at, refreshed_at);
        assert!(Arc::ptr_eq(&first, &service.guild_roles("first").unwrap()));
        assert!(Arc::ptr_eq(
            &second,
            &service.guild_roles("second").unwrap()
        ));
    }
}
