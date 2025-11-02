use minecraft_protocol::prelude::{
    BinaryReader, BinaryReaderError, DecodePacket, ProtocolVersion, Uuid, VarInt,
};
use std::convert::TryFrom;

pub struct ChatCommandPacket {
    pub command: String,
}

impl ChatCommandPacket {
    fn read_argument_signatures(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
        count: usize,
        use_fixed_length: bool,
    ) -> Result<(), BinaryReaderError> {
        for _ in 0..count {
            let _ = String::decode(reader, protocol_version)?;
            if use_fixed_length {
                let mut buffer = [0u8; 256];
                reader.read_bytes(&mut buffer)?;
            } else {
                let length = usize::try_from(reader.read::<VarInt>()?.inner())
                    .map_err(|_| BinaryReaderError::Custom)?;
                let mut buffer = vec![0u8; length];
                reader.read_bytes(&mut buffer)?;
            }
        }
        Ok(())
    }

    fn read_last_seen_update(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
    ) -> Result<(), BinaryReaderError> {
        let previous = usize::try_from(reader.read::<VarInt>()?.inner())
            .map_err(|_| BinaryReaderError::Custom)?;
        for _ in 0..previous {
            let _ = Uuid::decode(reader, protocol_version)?;
            let length = usize::try_from(reader.read::<VarInt>()?.inner())
                .map_err(|_| BinaryReaderError::Custom)?;
            let mut buffer = vec![0u8; length];
            reader.read_bytes(&mut buffer)?;
        }

        if bool::decode(reader, protocol_version)? {
            let _ = Uuid::decode(reader, protocol_version)?;
            let length = usize::try_from(reader.read::<VarInt>()?.inner())
                .map_err(|_| BinaryReaderError::Custom)?;
            let mut buffer = vec![0u8; length];
            reader.read_bytes(&mut buffer)?;
        }

        Ok(())
    }
}

impl DecodePacket for ChatCommandPacket {
    fn decode(
        reader: &mut BinaryReader,
        protocol_version: ProtocolVersion,
    ) -> Result<Self, BinaryReaderError> {
        let command = String::decode(reader, protocol_version)?;

        if protocol_version.between_inclusive(ProtocolVersion::V1_19, ProtocolVersion::V1_20_3) {
            let _timestamp = reader.read::<i64>()?;
            let _salt = reader.read::<i64>()?;
            let signature_count = usize::try_from(reader.read::<VarInt>()?.inner())
                .map_err(|_| BinaryReaderError::Custom)?;
            let use_fixed_length = protocol_version.is_after_inclusive(ProtocolVersion::V1_20);
            Self::read_argument_signatures(
                reader,
                protocol_version,
                signature_count,
                use_fixed_length,
            )?;

            if protocol_version.is_after_inclusive(ProtocolVersion::V1_20) {
                let _message_count = reader.read::<VarInt>()?;
                let mut acknowledged = [0u8; 3];
                reader.read_bytes(&mut acknowledged)?;
            } else {
                let _signed_preview = bool::decode(reader, protocol_version)?;
                Self::read_last_seen_update(reader, protocol_version)?;
            }
        }

        Ok(Self { command })
    }
}
