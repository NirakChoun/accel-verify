//! The checked form of a program. If it exists, every name is resolved.

use crate::diagnostic::Span;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub buffers: Vec<Buffer>,
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buffer {
    pub name: String,
    pub size: u64,
    pub span: Span,
}

/// Bytes `range` of buffer number `buffer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub buffer: usize,
    pub range: Range<u64>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Load(Access),
    Store(Access),
    Compute { output: Access, inputs: Vec<Access> },
    Sync(Span),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Dma,
    Compute,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Engine::Dma => "dma",
            Engine::Compute => "compute",
        }
    }
}

impl Op {
    /// The engine that runs this, or `None` for `sync`.
    pub fn engine(&self) -> Option<Engine> {
        match self {
            Op::Load(_) | Op::Store(_) => Some(Engine::Dma),
            Op::Compute { .. } => Some(Engine::Compute),
            Op::Sync(_) => None,
        }
    }

    pub fn reads(&self) -> &[Access] {
        match self {
            Op::Store(a) => std::slice::from_ref(a),
            Op::Compute { inputs, .. } => inputs,
            Op::Load(_) | Op::Sync(_) => &[],
        }
    }

    pub fn write(&self) -> Option<&Access> {
        match self {
            Op::Load(a) => Some(a),
            Op::Compute { output, .. } => Some(output),
            Op::Store(_) | Op::Sync(_) => None,
        }
    }
}
