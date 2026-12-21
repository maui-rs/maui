#![doc = include_str!("../README.md")]

use std::num::{NonZeroU32, NonZeroU64};

/// Reference batch shared by the protocol, bridge and C API tests.
#[cfg(any(test, feature = "test-assets"))]
#[doc(hidden)]
pub const TEST_SET_TEXT: &[u8; 64] = include_bytes!("../tests/set_text.bin");

/// Header length in bytes, independent of the native ABI.
pub const HEADER_LEN: usize = 40;
pub const COMMAND_LEN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowId(pub NonZeroU64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId(pub NonZeroU64);

/// The low 20 bits are a nonzero slot. The high 12 bits are its generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeId(u32);

impl NodeId {
    pub fn new(raw: u32) -> Result<Self, DecodeError> {
        if raw & 0x000f_ffff == 0 {
            return Err(DecodeError::InvalidId);
        }
        Ok(Self(raw))
    }

    pub fn slot(self) -> u32 {
        self.0 & 0x000f_ffff
    }

    pub fn generation(self) -> u16 {
        (self.0 >> 20) as u16
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    InvalidHeader,
    VersionMismatch,
    InvalidLength,
    InvalidId,
    InvalidCommand,
    InvalidText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Column,
    Text,
    Button,
    Row,
    Scroll,
    Image,
    Input,
    List,
}

impl NodeKind {
    pub fn is_container(self) -> bool {
        matches!(self, Self::Column | Self::Row | Self::Scroll | Self::List)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operation<'a> {
    Create(NodeKind),
    RemoveSubtree,
    AppendChild(NodeId),
    SetRoot,
    SetWidth(f32),
    SetHeight(f32),
    SetBackground(u32),
    SetText(&'a str),
    BindActivate(NonZeroU32),
    UnbindActivate,
    BindChange(NonZeroU32),
    UnbindChange,
    SetListener(u8, Option<NonZeroU32>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Command<'a> {
    pub node: NodeId,
    pub operation: Operation<'a>,
}

/// A borrowed batch. Parsing checks framing. Iterate the commands for payload validation.
#[derive(Debug)]
pub struct Batch<'a> {
    pub window: WindowId,
    pub request: RequestId,
    pub base_revision: u64,
    instructions: &'a [u8],
    data: &'a [u8],
}

impl<'a> Batch<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, DecodeError> {
        use DecodeError::*;
        let (header, body) = bytes.split_at_checked(HEADER_LEN).ok_or(InvalidLength)?;
        if &header[..4] != b"MAUI" {
            return Err(InvalidHeader);
        }
        if header[4..8] != [1, 0, 0, 0] {
            return Err(VersionMismatch);
        }
        // All ranges below are within the fixed-size header.
        let read =
            |offset: usize| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
        let count = u32::from_le_bytes(header[32..36].try_into().unwrap()) as usize;
        let data_len = u32::from_le_bytes(header[36..40].try_into().unwrap()) as usize;
        let command_bytes = count.checked_mul(COMMAND_LEN).ok_or(InvalidLength)?;
        let (instructions, data) = body.split_at_checked(command_bytes).ok_or(InvalidLength)?;
        if data.len() != data_len {
            return Err(InvalidLength);
        }
        Ok(Self {
            window: WindowId(NonZeroU64::new(read(8)).ok_or(InvalidId)?),
            request: RequestId(NonZeroU64::new(read(16)).ok_or(InvalidId)?),
            base_revision: read(24),
            instructions,
            data,
        })
    }

    pub fn commands(&self) -> impl ExactSizeIterator<Item = Result<Command<'a>, DecodeError>> + '_ {
        self.instructions.chunks_exact(COMMAND_LEN).map(|record| {
            use DecodeError::*;
            let opcode = u16::from_le_bytes(record[0..2].try_into().unwrap());
            if record[2..4] != [0, 0] {
                return Err(InvalidCommand);
            }
            let node = NodeId::new(u32::from_le_bytes(record[4..8].try_into().unwrap()))?;
            let a = u32::from_le_bytes(record[8..12].try_into().unwrap());
            let b = u32::from_le_bytes(record[12..16].try_into().unwrap());
            let dimension = f32::from_bits(a);
            let operation = match (opcode, a, b) {
                (1, 1, 0) => Operation::Create(NodeKind::Column),
                (1, 2, 0) => Operation::Create(NodeKind::Text),
                (1, 3, 0) => Operation::Create(NodeKind::Button),
                (1, 4, 0) => Operation::Create(NodeKind::Row),
                (1, 5, 0) => Operation::Create(NodeKind::Scroll),
                (1, 6, 0) => Operation::Create(NodeKind::Image),
                (1, 7, 0) => Operation::Create(NodeKind::Input),
                (1, 8, 0) => Operation::Create(NodeKind::List),
                (2, 0, 0) => Operation::RemoveSubtree,
                (3, _, 0) => Operation::AppendChild(NodeId::new(a)?),
                (5, 0, 0) => Operation::SetRoot,
                (10, _, 0) if dimension.is_finite() && dimension >= 0.0 => {
                    Operation::SetWidth(dimension)
                }
                (11, _, 0) if dimension.is_finite() && dimension >= 0.0 => {
                    Operation::SetHeight(dimension)
                }
                (12, _, 0) => Operation::SetBackground(a),
                (20, _, _) => {
                    let start = a as usize;
                    let end = start.checked_add(b as usize).ok_or(InvalidLength)?;
                    let value = self.data.get(start..end).ok_or(InvalidLength)?;
                    Operation::SetText(std::str::from_utf8(value).map_err(|_| InvalidText)?)
                }
                (30, 1, _) => Operation::BindActivate(NonZeroU32::new(b).ok_or(InvalidId)?),
                (31, 1, 0) => Operation::UnbindActivate,
                (30, 4, _) => Operation::BindChange(NonZeroU32::new(b).ok_or(InvalidId)?),
                (31, 4, 0) => Operation::UnbindChange,
                (30, 5..=8, _) => {
                    Operation::SetListener(a as u8, Some(NonZeroU32::new(b).ok_or(InvalidId)?))
                }
                (31, 5..=8, 0) => Operation::SetListener(a as u8, None),
                _ => return Err(InvalidCommand),
            };
            Ok(Command { node, operation })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_reference_batch_and_rejects_malformed_inputs() {
        let sample = TEST_SET_TEXT;
        let batch = Batch::parse(sample).unwrap();
        assert_eq!(batch.request.0.get(), 43);
        assert_eq!(batch.base_revision, 1);
        assert_eq!(
            batch.commands().next().unwrap().unwrap().operation,
            Operation::SetText("demo.png")
        );
        for end in 0..sample.len() {
            assert!(Batch::parse(&sample[..end]).is_err(), "{end}");
        }
        for (offset, value) in [(0, 0), (4, 2), (8, 0), (16, 0), (35, 255), (36, 7)] {
            let mut bad = *sample;
            bad[offset] = value;
            assert!(Batch::parse(&bad).is_err(), "{offset}");
        }
        for (offset, value) in [(40, 0), (42, 1), (44, 0), (51, 255), (52, 9), (56, 255)] {
            let mut bad = *sample;
            bad[offset] = value;
            assert!(
                Batch::parse(&bad)
                    .unwrap()
                    .commands()
                    .next()
                    .unwrap()
                    .is_err(),
                "{offset}"
            );
        }
        assert!(NodeId::new(1 << 20).is_err());
    }
}
