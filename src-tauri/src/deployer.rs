//! Runs queued deployments on a background thread and reports them to the
//! window: `deploy-queue` while jobs wait or run, `deploy-finished` after each.

use std::{sync::Arc, thread, time::Instant};

use modwake_core::{DeployReport, GameId};
use serde::Serialize;

use crate::{error::CommandResult, loadorder, service, state::AppState};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Finished {
    game_id: GameId,
    report: Option<DeployReport>,
    error: Option<String>,
}

/// Tells the window how a deployment went. It notifies the user and asks
/// about files that were already in the game folder.
pub fn finished(state: &AppState, game: &GameId, result: CommandResult<DeployReport>) {
    let (report, error) = match result {
        Ok(report) => (Some(report), None),
        Err(err) => {
            eprintln!("deploy failed: {err}");
            (None, Some(err.user_message()))
        }
    };
    state.emit(
        "deploy-finished",
        Finished {
            game_id: game.clone(),
            report,
            error,
        },
    );
}

pub fn start(state: Arc<AppState>) {
    thread::Builder::new()
        .name("deployer".into())
        .spawn(move || loop {
            let game = state.deploys.next();
            state.emit_deploy_queue();
            let mut last_emit = Instant::now();
            let result = service::deploy_game_with(&state, &game, &mut |done, total| {
                state.deploys.progress(
                    u32::try_from(done).unwrap_or(u32::MAX),
                    u32::try_from(total).unwrap_or(u32::MAX),
                );
                if last_emit.elapsed().as_millis() > 100 || done == total {
                    last_emit = Instant::now();
                    state.emit_deploy_queue();
                }
            });
            if result.is_ok() {
                loadorder::after_deploy(&state, &game);
            }
            state.deploys.finish();
            finished(&state, &game, result);
            state.emit_deploy_queue();
        })
        .expect("failed to start the deployer thread");
}
