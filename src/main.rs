//! Tiny CLI that clears server-side unread counts on a Matrix homeserver by
//! marking every joined room as read. This replicates the logic of the FFI
//! `Client::mark_all_rooms_as_read` (which has no equivalent on the plain
//! `matrix-sdk` crate): for each joined room, send a fully-read marker plus a
//! private read receipt for the room's latest event, falling back to clearing
//! the unread flag for rooms with no events.
//!
//! Built without the `e2e-encryption` feature on purpose: read receipts are
//! never encrypted, and skipping crypto means we never touch device keys, so
//! this cannot disturb an existing Element session on the server.

use anyhow::{anyhow, Context, Result};
use clap::Parser;
use matrix_sdk::{
    authentication::{matrix::MatrixSession, SessionTokens},
    config::SyncSettings,
    room::Receipts,
    ruma::{device_id, OwnedUserId},
    Client, SessionMeta,
};

#[derive(Parser)]
#[command(
    about = "Mark all joined Matrix rooms as read (clears server-side unread counts)"
)]
struct Args {
    /// Your full Matrix user id, e.g. @you:example.org
    #[arg(long)]
    user_id: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let user_id: OwnedUserId = args
        .user_id
        .parse()
        .map_err(|e| anyhow!("invalid --user-id {:?}: {e}", args.user_id))?;

    // Token from env, with an interactive hidden prompt as fallback.
    let access_token = match std::env::var("MATRIX_ACCESS_TOKEN") {
        Ok(t) if !t.trim().is_empty() => t,
        _ => rpassword::prompt_password("Matrix access token: ")
            .context("failed to read access token")?,
    };
    let access_token = access_token.trim().to_owned();

    println!("Discovering homeserver for {} ...", user_id.server_name());
    let client = Client::builder()
        .server_name_or_homeserver_url(user_id.server_name().as_str())
        .build()
        .await
        .context("failed to build client / discover homeserver")?;

    // Device id is a throwaway label: the server resolves the real device from
    // the access token, and with crypto off the device id is never used.
    let session = MatrixSession {
        meta: SessionMeta {
            user_id: user_id.clone(),
            device_id: device_id!("MARKREAD").to_owned(),
        },
        tokens: SessionTokens {
            access_token,
            refresh_token: None,
        },
    };
    client
        .restore_session(session)
        .await
        .context("failed to restore session (is the access token valid?)")?;

    println!("Syncing ...");
    let response = client
        .sync_once(SyncSettings::default())
        .await
        .context("initial sync failed")?;

    let mut marked = 0usize;
    let mut cleared = 0usize;
    let mut errors = 0usize;

    let total = response.rooms.joined.len();
    println!("Marking {total} joined room(s) as read ...");

    // Primary path: rooms returned by the initial sync, using their latest event.
    for (i, (room_id, joined)) in response.rooms.joined.iter().enumerate() {
        let Some(room) = client.get_room(room_id) else {
            continue;
        };
        let latest_event = joined
            .timeline
            .events
            .iter()
            .rev()
            .find_map(|ev| ev.event_id());

        match latest_event {
            Some(event_id) => {
                let receipts = Receipts::new()
                    .fully_read_marker(event_id.clone())
                    .private_read_receipt(event_id);
                match room.send_multiple_receipts(receipts).await {
                    Ok(()) => {
                        marked += 1;
                        println!("  [{}/{total}] {room_id} — read", i + 1);
                    }
                    Err(e) => {
                        errors += 1;
                        eprintln!("  [{}/{total}] {room_id} — ERROR sending receipts: {e}", i + 1);
                    }
                }
            }
            None => match room.set_unread_flag(false).await {
                Ok(()) => {
                    cleared += 1;
                    println!("  [{}/{total}] {room_id} — unread flag cleared (no events)", i + 1);
                }
                Err(e) => {
                    errors += 1;
                    eprintln!("  [{}/{total}] {room_id} — ERROR clearing flag: {e}", i + 1);
                }
            },
        }
    }

    // Cover any joined room that didn't appear in the sync `joined` map (e.g. no
    // events), mirroring the FFI's `rooms_filtered(JOINED)` full coverage.
    for room in client.joined_rooms() {
        if response.rooms.joined.contains_key(room.room_id()) {
            continue;
        }
        match room.set_unread_flag(false).await {
            Ok(()) => {
                cleared += 1;
                println!("  {} — unread flag cleared (not in sync)", room.room_id());
            }
            Err(e) => {
                errors += 1;
                eprintln!("  {} — ERROR clearing flag: {e}", room.room_id());
            }
        }
    }

    println!(
        "Done: {marked} room(s) marked read, {cleared} unread flag(s) cleared, {errors} error(s)."
    );
    Ok(())
}
