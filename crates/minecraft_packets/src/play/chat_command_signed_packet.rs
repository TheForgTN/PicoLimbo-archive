use minecraft_protocol::prelude::{
    BinaryReader, BinaryReaderError, DecodePacket, ProtocolVersion, VarInt,
};
use std::convert::TryFrom;

pub struct ChatCommandSignedPacket {
    pub command: String,
}

impl DecodePacket for ChatCommandSignedPacket {
    fn decode(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
    ) -> Result<Self, BinaryReaderError> {
        let command = String::decode(reader, protocol_version)?;
        let _timestamp = reader.read::<i64>()?;
        let _salt = reader.read::<i64>()?;

        let signature_count = usize::try_from(reader.read::<VarInt>()?.inner())
            .map_err(|_| BinaryReaderError::Custom)?;
        for _ in 0..signature_count {
            let _ = String::decode(reader, protocol_version)?;
            let mut signature = [0u8; 256];
            reader.read_bytes(&mut signature)?;
        }

        let _message_count = reader.read::<VarInt>()?;
        let mut acknowledged = [0u8; 3];
        reader.read_bytes(&mut acknowledged)?;

        Ok(Self { command })
    }
}
