//! Pure domain types: `Ms`, `Frames`, `Segment`, `SegmentList`, `EditOp`.

pub mod segment;
pub mod time;

pub use segment::{
    EditOp, IdSource, ModelError, Segment, SegmentId, SegmentList, SeqIdSource, TimingSource,
    WordTiming, MIN_SEGMENT_DURATION,
};
pub use time::{Db, Frames, Ms, SampleRate, Semitones};
