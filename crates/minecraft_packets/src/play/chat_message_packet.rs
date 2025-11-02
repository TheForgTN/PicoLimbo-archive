use minecraft_protocol::prelude::{
    BinaryReader, BinaryReaderError, DecodePacket, ProtocolVersion, Uuid, VarInt,
};
use std::convert::TryFrom;

pub struct ChatMessagePacket {
    pub message: String,
}

impl ChatMessagePacket {
    fn read_previous_messages(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
    ) -> Result<(), BinaryReaderError> {
        let count = usize::try_from(reader.read::<VarInt>()?.inner())
            .map_err(|_| BinaryReaderError::Custom)?;
        for _ in 0..count {
            let _ = Uuid::decode(reader, protocol_version)?;
            let length = usize::try_from(reader.read::<VarInt>()?.inner())
                .map_err(|_| BinaryReaderError::Custom)?;
            let mut buffer = vec![0u8; length];
            reader.read_bytes(&mut buffer)?;
        }
        Ok(())
    }
}

impl DecodePacket for ChatMessagePacket {
    fn decode(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
    ) -> Result<Self, BinaryReaderError> {
        let message = String::decode(reader, protocol_version)?;

        if protocol_version.between_inclusive(ProtocolVersion::V1_19, ProtocolVersion::V1_19_4) {
            let _timestamp = reader.read::<i64>()?;
            let _salt = reader.read::<i64>()?;
            let length = usize::try_from(reader.read::<VarInt>()?.inner())
                .map_err(|_| BinaryReaderError::Custom)?;
            let mut signature = vec![0u8; length];
            reader.read_bytes(&mut signature)?;
            let _signed_preview = bool::decode(reader, protocol_version)?;
            Self::read_previous_messages(reader, protocol_version)?;

            if bool::decode(reader, protocol_version)? {
                let _ = Uuid::decode(reader, protocol_version)?;
                let length = usize::try_from(reader.read::<VarInt>()?.inner())
                    .map_err(|_| BinaryReaderError::Custom)?;
                let mut buffer = vec![0u8; length];
                reader.read_bytes(&mut buffer)?;
            }
        } else if protocol_version.is_after_inclusive(ProtocolVersion::V1_20) {
            let _timestamp = reader.read::<i64>()?;
            let _salt = reader.read::<i64>()?;
            if bool::decode(reader, protocol_version)? {
                let mut buffer = [0u8; 256];
                reader.read_bytes(&mut buffer)?;
            }
            let _offset = reader.read::<VarInt>()?;
            let mut acknowledged = [0u8; 3];
            reader.read_bytes(&mut acknowledged)?;
        }

        Ok(Self { message })
    }
}
