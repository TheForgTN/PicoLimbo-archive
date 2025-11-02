use crate::handlers::configuration::{send_message, world_position_to_chunk_position};
use crate::handlers::play::send_chunks_circularly::CircularChunkPacketIterator;
use crate::server::batch::Batch;
use crate::server::client_state::ClientState;
use crate::server::packet_handler::{PacketHandler, PacketHandlerError};
use crate::server::packet_registry::PacketRegistry;
use crate::server_state::{ServerState, WorldManagerError, WorldSelection};
use minecraft_packets::play::chat_command_packet::ChatCommandPacket;
use minecraft_packets::play::chat_command_signed_packet::ChatCommandSignedPacket;
use minecraft_packets::play::chat_message_packet::ChatMessagePacket;
use minecraft_packets::play::set_chunk_cache_center_packet::SetCenterChunkPacket;
use minecraft_packets::play::synchronize_player_position_packet::SynchronizePlayerPositionPacket;
use minecraft_protocol::prelude::{ProtocolVersion, State};
use pico_structures::prelude::World;
use pico_text_component::prelude::Component;
use registries::get_plains_biome_index;
use std::sync::Arc;
use tracing::{debug, error};

const UNKNOWN_COMMAND: &str = "Unknown command.";
const WORLD_USAGE: &str = "Usage: /world <name>";

impl PacketHandler for ChatCommandPacket {
    fn handle(
        &self,
        client_state: &mut ClientState,
        server_state: &ServerState,
    ) -> Result<Batch<PacketRegistry>, PacketHandlerError> {
        process_world_command(&self.command, false, client_state, server_state)
    }
}

impl PacketHandler for ChatCommandSignedPacket {
    fn handle(
        &self,
        client_state: &mut ClientState,
        server_state: &ServerState,
    ) -> Result<Batch<PacketRegistry>, PacketHandlerError> {
        process_world_command(&self.command, false, client_state, server_state)
    }
}

impl PacketHandler for ChatMessagePacket {
    fn handle(
        &self,
        client_state: &mut ClientState,
        server_state: &ServerState,
    ) -> Result<Batch<PacketRegistry>, PacketHandlerError> {
        process_world_command(&self.message, true, client_state, server_state)
    }
}

fn process_world_command(
    raw_input: &str,
    is_chat_message: bool,
    client_state: &mut ClientState,
    server_state: &ServerState,
) -> Result<Batch<PacketRegistry>, PacketHandlerError> {
    if client_state.state() != State::Play {
        return Err(PacketHandlerError::invalid_state(
            "Cannot execute commands before entering play state",
        ));
    }

    let normalized = normalize_command(raw_input, is_chat_message);
    let Some(normalized) = normalized else {
        return Ok(Batch::new());
    };

    let mut parts = normalized.split_whitespace();
    let Some(label) = parts.next() else {
        return Ok(Batch::new());
    };

    if !label.eq_ignore_ascii_case("world") {
        return Ok(send_unknown_command(client_state, server_state));
    }

    match parts.next() {
        Some(subcommand) if subcommand.eq_ignore_ascii_case("list") => {
            Ok(show_available_worlds(client_state, server_state))
        }
        Some(target_world) => load_world(target_world, client_state, server_state),
        None => Ok(show_available_worlds(client_state, server_state)),
    }
}

fn normalize_command(raw: &str, is_chat_message: bool) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if is_chat_message {
        if !trimmed.starts_with('/') {
            return None;
        }
        return Some(trimmed.trim_start_matches('/'));
    }

    Some(trimmed)
}

fn load_world(
    requested: &str,
    client_state: &mut ClientState,
    server_state: &ServerState,
) -> Result<Batch<PacketRegistry>, PacketHandlerError> {
    let mut batch = Batch::new();
    let protocol_version = client_state.protocol_version();

    match server_state.world_manager().load_world(requested) {
        Ok(selection) => {
            let WorldSelection {
                display_name,
                world,
            } = selection;
            debug!("Switching player to world '{}'", display_name);
            client_state.set_current_world(Arc::clone(&world));
            send_text(
                &mut batch,
                protocol_version,
                &format!("Loading world '{}'...", display_name),
            );
            queue_world_packets(
                &mut batch,
                client_state,
                server_state,
                protocol_version,
                Arc::clone(&world),
            )?;
            send_text(
                &mut batch,
                protocol_version,
                &format!("Now viewing world '{}'", display_name),
            );
            Ok(batch)
        }
        Err(error) => {
            handle_world_error(&mut batch, protocol_version, error, server_state)?;
            Ok(batch)
        }
    }
}

fn queue_world_packets(
    batch: &mut Batch<PacketRegistry>,
    client_state: &mut ClientState,
    server_state: &ServerState,
    protocol_version: ProtocolVersion,
    world: Arc<World>,
) -> Result<(), PacketHandlerError> {
    use minecraft_packets::play::game_event_packet::GameEventPacket;

    let (x, y, z) = server_state.spawn_position();
    let (yaw, pitch) = server_state.spawn_rotation();
    let dimension = server_state.spawn_dimension();
    let view_distance = server_state.view_distance();

    let biome_index = get_plains_biome_index(protocol_version).ok_or_else(|| {
        PacketHandlerError::invalid_state(&format!(
            "Cannot find plains biome index for version {protocol_version}"
        ))
    })?;

    let center_chunk = world_position_to_chunk_position((x, z))?;

    if protocol_version.is_after_inclusive(ProtocolVersion::V1_19) {
        let center_packet = SetCenterChunkPacket::new(center_chunk.0, center_chunk.1);
        batch.queue(|| PacketRegistry::SetCenterChunk(center_packet));
        let event_packet = GameEventPacket::start_waiting_for_chunks(0.0);
        batch.queue(|| PacketRegistry::GameEvent(event_packet));
    }

    let iterator = CircularChunkPacketIterator::new(
        center_chunk,
        view_distance,
        Some(world),
        biome_index,
        dimension,
        protocol_version,
    );
    batch.chain_iter(iterator);

    let teleport_packet = SynchronizePlayerPositionPacket::new(x, y, z, yaw, pitch);
    batch.queue(|| PacketRegistry::SynchronizePlayerPosition(teleport_packet));
    client_state.set_feet_position(y);

    Ok(())
}

fn handle_world_error(
    batch: &mut Batch<PacketRegistry>,
    protocol_version: ProtocolVersion,
    error: WorldManagerError,
    server_state: &ServerState,
) -> Result<(), PacketHandlerError> {
    match error {
        WorldManagerError::WorldNotFound(name) => {
            send_text(
                batch,
                protocol_version,
                &format!(
                    "World '{}' was not found in {}",
                    name,
                    server_state.world_manager().directory().display()
                ),
            );
            append_available_worlds(batch, protocol_version, server_state);
        }
        WorldManagerError::InvalidWorldName(name) => {
            send_text(
                batch,
                protocol_version,
                &format!("Invalid world name '{}'.", name),
            );
            send_text(batch, protocol_version, WORLD_USAGE);
        }
        WorldManagerError::EmptyWorldName => {
            send_text(batch, protocol_version, WORLD_USAGE);
        }
        other => {
            error!("Failed to load world: {other}");
            send_text(
                batch,
                protocol_version,
                "An error occurred while loading the world.",
            );
        }
    }
    Ok(())
}

fn show_available_worlds(
    client_state: &mut ClientState,
    server_state: &ServerState,
) -> Batch<PacketRegistry> {
    let protocol_version = client_state.protocol_version();
    let mut batch = Batch::new();
    append_available_worlds(&mut batch, protocol_version, server_state);
    batch
}

fn append_available_worlds(
    batch: &mut Batch<PacketRegistry>,
    protocol_version: ProtocolVersion,
    server_state: &ServerState,
) {
    match server_state.world_manager().available_worlds() {
        Ok(worlds) if !worlds.is_empty() => {
            let joined = worlds.join(", ");
            send_text(
                batch,
                protocol_version,
                &format!("Available worlds: {joined}"),
            );
        }
        Ok(_) => {
            send_text(
                batch,
                protocol_version,
                &format!(
                    "No worlds were found in {}",
                    server_state.world_manager().directory().display()
                ),
            );
        }
        Err(err) => {
            error!("Failed to read worlds directory: {err}");
            send_text(
                batch,
                protocol_version,
                "Unable to list available worlds right now.",
            );
        }
    }
    send_text(batch, protocol_version, WORLD_USAGE);
}

fn send_unknown_command(
    client_state: &mut ClientState,
    server_state: &ServerState,
) -> Batch<PacketRegistry> {
    let mut batch = Batch::new();
    let protocol_version = client_state.protocol_version();
    send_text(&mut batch, protocol_version, UNKNOWN_COMMAND);
    append_available_worlds(&mut batch, protocol_version, server_state);
    batch
}

fn send_text(batch: &mut Batch<PacketRegistry>, protocol_version: ProtocolVersion, text: &str) {
    let component = Component::new(text);
    send_message(batch, &component, protocol_version);
}
