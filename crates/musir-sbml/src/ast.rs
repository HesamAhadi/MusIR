use std::collections::BTreeMap;

use musir_core::Rational;

/// Cell data type (Chapter 4.6.3): active (remaining_quanta, is_attack, velocity) or silent [].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Silent,
    Active {
        remaining: u32,
        is_attack: bool,
        velocity: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbmlRow {
    /// Pitch index (MIDI) or None if declared as 'rest' padding row.
    pub pitch: Option<i32>,
    pub key_label: String,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbmlBlock {
    pub index: u32,
    pub rows: Vec<SbmlRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbmlInstrument {
    pub name: String,
    pub blocks: Vec<SbmlBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbmlProgram {
    /// Temporal quantum delta_t (duration of one column, in whole-note rational units).
    pub quantum: Rational,
    /// Number of temporal columns w per block.
    pub block_width: usize,
    /// Optional BPM metadata (default 120 BPM per 4.11.7).
    pub bpm: Option<Rational>,
    /// Performance directive overriding E-S004 release separation (Section 4.6.4 item 4).
    pub release_separation: bool,
    pub instruments: Vec<SbmlInstrument>,
}

/// 4D Sparse Block Tensor with O(1) random block access (Section 4.6.5 & Table 4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparseBlockTensor {
    pub quantum: Rational,
    pub block_width: usize,
    pub num_blocks: usize,
    pub bpm: Rational,
    pub instrument_names: Vec<String>,
    /// Indexed by (instrument_idx, block_number_1based) -> map of (pitch, col_1based) -> Cell::Active.
    pub blocks: BTreeMap<(usize, u32), BTreeMap<(i32, usize), Cell>>,
}

impl SparseBlockTensor {
    /// O(1) / O(log B) random access to all active cells of an instrument within a specific block.
    pub fn get_block(&self, inst_idx: usize, block_index: u32) -> Option<&BTreeMap<(i32, usize), Cell>> {
        self.blocks.get(&(inst_idx, block_index))
    }

    pub fn active_cell_count(&self) -> usize {
        self.blocks.values().map(BTreeMap::len).sum()
    }
}
