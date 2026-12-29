/*
 * @file tracker.rs
 * @brief Follows which code writes what, and what is executed after that.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Follows which code writes what, and what is executed after that.
//!
//! It is on the path of every instruction, so [`Tracker::before`] and
//! [`Tracker::write`] only do what is needed when nothing new happens. The rest
//! is in [`Tracker::visit`], which the session also calls when the memory has to
//! be looked at.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::ops::ControlFlow;

use tailjump_core::machine::{Before, Events, Hooks, Transfer, TransferKind, Write};
use tailjump_core::mem::{AddressSpace, ObjectId, PAGE_SIZE, PageSpan};

use crate::candidate::{self, Candidate, Departure, Standing};
use crate::evidence::{Evidence, Group};
use crate::layer::{Layer, LayerRegion, LayerSummary, Transition};
use crate::limits::{AnalysisLimit, AnalysisLimits};
use crate::shadow::{
    EXECUTED, FRESH, Frames, Full, LAYER, LAYERS, PAGE_BYTES, Place, Shadow, Shadows, Writer, split,
};
use crate::verdict::Doubt;

/// @brief Sizes of a call without prefixes. The one of `call rel32` is 5.
const CALL_SIZES: [u64; 6] = [5, 2, 3, 4, 6, 7];

/// @brief Distance from which a branch to code of the same layer is far.
const FAR: u64 = 4096;

/// @brief Most regions that are listed for a layer.
const MOST_REGIONS: usize = 64;

/// @brief The tracker needs the session: to look at the memory, or to decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// @brief An instruction is about to be executed, and it has to be visited.
    Visit {
        /// @brief Its address.
        address: u64,
        /// @brief Its size.
        length: usize,
    },
    /// @brief A write was not recorded because there is no room.
    Full,
}

/// @brief What a visit to an instruction found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Visit {
    /// @brief Nothing else has to be done.
    Done,
    /// @brief The page of an address has to be looked for.
    Unknown(u64),
    /// @brief Execution went back to code that is older than a candidate. The
    /// candidate knows it now, and the visit has to be repeated.
    Returned,
    /// @brief It can be a candidate. The session decides, and then calls
    /// [`Tracker::commit`].
    Arrival(Arrival),
    /// @brief There is no room to record it. The visit has to be repeated.
    Full,
    /// @brief Its layer is deeper than the limit.
    TooDeep,
}

/// @brief Tells whether a branch goes far.
///
/// @param transfer The branch.
///
/// @return `true` if it does.
pub(crate) const fn is_far(transfer: &Transfer) -> bool {
    transfer.to.abs_diff(transfer.from) >= FAR
}

/// @brief Execution is about to enter code that has not been executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Arrival {
    /// @brief The address.
    pub address: u64,
    /// @brief Size of the instruction.
    pub length: usize,
    /// @brief Its layer.
    pub layer: u8,
    /// @brief The layer of the code before.
    pub from: u8,
    /// @brief The branch, if it was one.
    pub transfer: Option<Transfer>,
    /// @brief Whether the instruction starts a frame of its layer.
    pub starts_frame: bool,
}

/// @brief What the shadow says of an instruction.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// @brief The deepest layer of its bytes.
    layer: u8,
    /// @brief Whether some byte is generated and was not executed.
    new: bool,
    /// @brief Whether the first byte is.
    starts_new: bool,
    /// @brief Whether some new byte was written after the last frame of its
    /// layer started.
    fresh: bool,
    /// @brief The epoch of the first byte. It is the current one if it is new.
    epoch: u16,
}

/// @brief What is counted for each layer.
#[derive(Debug, Clone, Copy, Default)]
struct Counters {
    /// @brief See [`LayerSummary::written`].
    written: u64,
    /// @brief See [`LayerSummary::executed`].
    executed: u64,
    /// @brief See [`LayerSummary::frames`].
    frames: u32,
    /// @brief Whether executed code was written over in the current frame.
    losing: bool,
    /// @brief Frames in which that happened.
    lost: u32,
}

/// @brief A write that waits for room.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    /// @brief Address divided by the page size, if there is one.
    number: Option<u64>,
    /// @brief What was written.
    span: PageSpan,
    /// @brief The layer that it has now.
    layer: u8,
    /// @brief Who wrote it.
    instruction: u64,
}

/// @brief Everything that the analysis knows of the past. A clone, together with
/// a clone of the machine, is a snapshot.
#[derive(Clone)]
pub(crate) struct Tracker {
    /// @brief The layer of each byte.
    shadows: Shadows,
    /// @brief The layer of the instruction being executed.
    layer: u8,
    /// @brief The last branch.
    transfer: Option<Transfer>,
    /// @brief The number of the last candidate.
    epoch: u16,
    /// @brief The last candidate since which only newer code was executed, or 0.
    /// Code whose epoch is lower is older than it.
    floor: u16,
    /// @brief The frames of all the layers.
    frames: Frames,
    /// @brief The deepest layer executed.
    deepest: u8,
    /// @brief The deepest layer that can be executed.
    limit: u8,
    /// @brief Transitions to a layer that is less deep.
    backward: u64,
    /// @brief The counters of each layer.
    counters: Vec<Counters>,
    /// @brief The transitions.
    transitions: BTreeMap<(u8, u8), (u64, u64)>,
    /// @brief The candidates, in order.
    candidates: Vec<Candidate>,
    /// @brief How many were dropped.
    dropped: u64,
    /// @brief The writes that wait for room.
    waiting: Vec<Waiting>,
    /// @brief The address at which every arrival matters, if the analyst gave
    /// one.
    chosen: Option<u64>,
}

/// @brief Adds the bytes of a page to the regions of their layers.
///
/// @param\[in,out\] layers Every layer, by its number.
///
/// @param page Address of the page. It is not before those already added.
///
/// @param shadow What is known of its bytes.
fn add_page(layers: &mut [LayerSummary], page: u64, shadow: &Shadow) {
    for (address, byte) in (page..).zip(&shadow.bytes) {
        let layer = byte & LAYER;
        if layer == 0 {
            continue;
        }
        let Some(summary) = layers.get_mut(usize::from(layer)) else {
            continue;
        };
        let regions = &mut summary.regions;
        if regions
            .last()
            .is_none_or(|last| address.saturating_sub(last.end) >= PAGE_SIZE)
        {
            if regions.len() == MOST_REGIONS {
                continue;
            }
            regions.push(LayerRegion {
                start: address,
                end: address,
                bytes: 0,
                executed: 0,
            });
        }
        if let Some(region) = regions.last_mut() {
            region.end = region.end.max(address.saturating_add(1));
            region.bytes = region.bytes.saturating_add(1);
            let executed = u64::from(byte & EXECUTED != 0);
            region.executed = region.executed.saturating_add(executed);
        }
    }
}

impl Tracker {
    /// @brief Starts to follow a program that has executed nothing.
    ///
    /// @param space Its memory. All of it is the image.
    ///
    /// @param limits The limits.
    ///
    /// @return The tracker.
    pub fn new(space: &AddressSpace, limits: &AnalysisLimits) -> Self {
        let image: BTreeSet<ObjectId> = space
            .mappings()
            .filter_map(|mapping| mapping.backing.object())
            .map(|(object, _)| object)
            .collect();
        Self {
            shadows: Shadows::new(limits.shadow_bytes, image),
            layer: 0,
            transfer: None,
            epoch: 0,
            floor: 0,
            frames: Frames::new(),
            deepest: 0,
            limit: limits.layers.min(Layer::DEEPEST),
            backward: 0,
            counters: alloc::vec![Counters::default(); LAYERS],
            transitions: BTreeMap::new(),
            candidates: Vec::new(),
            dropped: 0,
            waiting: Vec::new(),
            chosen: None,
        }
    }

    /// @brief Reports every arrival at new code in an address, also if execution
    /// only continued there.
    ///
    /// @param address The address.
    ///
    /// @return The tracker.
    pub fn with_chosen(self, address: Option<u64>) -> Self {
        Self {
            chosen: address,
            ..self
        }
    }

    /// @brief Looks at the shadow of an instruction.
    ///
    /// @param address Its address.
    ///
    /// @param length Its size.
    ///
    /// @return What it says.
    ///
    /// @retval `Err(u64)` The page of this address has to be looked for first.
    #[inline]
    fn look(&self, address: u64, length: usize) -> Result<Look, u64> {
        let (number, offset) = split(address);
        let mut look = Look {
            layer: 0,
            new: false,
            starts_new: false,
            fresh: false,
            epoch: 0,
        };
        self.look_page(number, offset, length, &mut look, true)
            .map_err(|()| address)?;
        let first = PAGE_BYTES.saturating_sub(offset);
        if length > first {
            // An instruction can be in two pages.
            let next = number.wrapping_add(1);
            self.look_page(next, 0, length.saturating_sub(first), &mut look, false)
                .map_err(|()| next << 12)?;
        }
        Ok(look)
    }

    /// @brief Looks at the part of an instruction that is in one page.
    ///
    /// @param number The number of the page.
    ///
    /// @param offset Position of the first byte.
    ///
    /// @param length Number of bytes. Those after the end of the page are left
    /// out.
    ///
    /// @param\[in,out\] look What is known of the instruction.
    ///
    /// @param start Whether the instruction starts here.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(())` The page has to be looked for first.
    #[inline]
    fn look_page(
        &self,
        number: u64,
        offset: usize,
        length: usize,
        look: &mut Look,
        start: bool,
    ) -> Result<(), ()> {
        let slot = match self.shadows.find(number) {
            Place::Unknown => return Err(()),
            Place::Untracked => return Ok(()),
            Place::Tracked(slot) => slot,
        };
        let Some(shadow) = self.shadows.get(slot) else {
            return Ok(());
        };
        let end = offset.saturating_add(length).min(PAGE_BYTES);
        let Some(bytes) = shadow.bytes.get(offset..end) else {
            return Ok(());
        };
        for byte in bytes {
            look.layer = look.layer.max(byte & LAYER);
            let new = byte & EXECUTED == 0 && byte & LAYER != 0;
            look.new |= new;
            look.fresh |=
                new && byte & FRESH != 0 && !self.frames.started_after(*byte, shadow.frame);
        }
        if start && let Some(first) = bytes.first() {
            if first & EXECUTED != 0 {
                look.epoch = shadow.epoch(offset);
            } else if first & LAYER != 0 {
                look.starts_new = true;
                look.epoch = self.epoch;
            }
        }
        Ok(())
    }

    /// @brief Tells whether an instruction of generated code was executed
    /// before, in this layer and since the last candidate that still counts.
    /// There is nothing to record then.
    ///
    /// @param number The number of its page.
    ///
    /// @param offset Its position there.
    ///
    /// @param length Its size.
    ///
    /// @return `true` if it is so. `false` says nothing.
    #[inline]
    fn is_routine(&self, number: u64, offset: usize, length: usize) -> bool {
        let Place::Tracked(slot) = self.shadows.find(number) else {
            return false;
        };
        let Some(shadow) = self.shadows.get(slot) else {
            return false;
        };
        // Eight bytes at once. The few longer instructions and those at the end
        // of a page take the long way.
        let Some(Ok(bytes)) = shadow
            .bytes
            .get(offset..offset.saturating_add(8))
            .map(<[u8; 8]>::try_from)
        else {
            return false;
        };
        let expected = u64::from_le_bytes([self.layer | EXECUTED; 8]);
        let different = u64::from_le_bytes(bytes) ^ expected;
        // The position of the first one that is not as expected.
        let equal = usize::try_from(different.trailing_zeros() >> 3).unwrap_or_default();
        equal >= length && shadow.epoch(offset) >= self.floor
    }

    /// @brief Follows an instruction that is about to be executed.
    ///
    /// @param address Its address.
    ///
    /// @param length Its size.
    ///
    /// @return What the session has to do. Except for [`Visit::Returned`],
    /// nothing changed if there is something.
    pub fn visit(&mut self, address: u64, length: usize) -> Visit {
        let look = match self.look(address, length) {
            Ok(look) => look,
            Err(unknown) => return Visit::Unknown(unknown),
        };
        if look.layer > self.limit {
            return Visit::TooDeep;
        }
        if look.epoch < self.floor {
            self.close(look.epoch);
            return Visit::Returned;
        }
        if look.starts_new {
            let transfer = self.transfer.filter(|transfer| transfer.to == address);
            let kind = transfer.map(|transfer| transfer.kind);
            // A program has many conditional branches, and few of them go far. A
            // step of a packer can end in one that is always taken.
            let branch = match kind {
                None => false,
                Some(TransferKind::Conditional) => transfer.as_ref().is_some_and(is_far),
                Some(_) => true,
            };
            if look.layer != self.layer || branch || self.chosen == Some(address) {
                return Visit::Arrival(Arrival {
                    address,
                    length,
                    layer: look.layer,
                    from: self.layer,
                    transfer,
                    starts_frame: self.starts_frame(look),
                });
            }
        }
        self.settle(address, length, look)
    }

    /// @brief Tells whether an instruction starts a frame of its layer.
    ///
    /// @param look What the shadow says of it.
    ///
    /// @return `true` if it was written after the last one started, or is the
    /// first one of the layer that is executed.
    fn starts_frame(&self, look: Look) -> bool {
        look.new && (look.fresh || self.counters_of(look.layer).frames == 0)
    }

    /// @brief Records that an instruction is executed, after an arrival.
    ///
    /// @param address Its address.
    ///
    /// @param length Its size.
    ///
    /// @return [`Visit::Done`], or what has to be done before trying again.
    pub fn commit(&mut self, address: u64, length: usize) -> Visit {
        match self.look(address, length) {
            Ok(look) => self.settle(address, length, look),
            Err(unknown) => Visit::Unknown(unknown),
        }
    }

    /// @brief Records that an instruction is executed.
    ///
    /// @param address Its address.
    ///
    /// @param length Its size.
    ///
    /// @param look What the shadow says of it.
    ///
    /// @return [`Visit::Done`] or [`Visit::Full`].
    fn settle(&mut self, address: u64, length: usize, look: Look) -> Visit {
        if look.new {
            let starts_frame = self.starts_frame(look);
            let (number, offset) = split(address);
            let first = PAGE_BYTES.saturating_sub(offset).min(length);
            let parts = [
                (number, offset, first),
                (number.wrapping_add(1), 0, length.saturating_sub(first)),
            ];
            let mut count: u64 = 0;
            for (number, offset, length) in parts {
                if length == 0 {
                    continue;
                }
                if let Place::Tracked(slot) = self.shadows.find(number) {
                    match self.shadows.execute(slot, offset, length, self.epoch) {
                        Ok(bytes) => count = count.saturating_add(bytes),
                        Err(Full) => return Visit::Full,
                    }
                    if let Some(shadow) = self.shadows.get_mut(slot) {
                        shadow.address = Some(number << 12);
                    }
                }
            }
            if let Some(counters) = self.counters.get_mut(usize::from(look.layer)) {
                counters.executed = counters.executed.saturating_add(count);
                if starts_frame {
                    counters.frames = counters.frames.saturating_add(1);
                    if counters.losing {
                        counters.losing = false;
                        counters.lost = counters.lost.saturating_add(1);
                    }
                    self.frames.start(look.layer);
                }
            }
        }
        if look.layer != self.layer {
            let (count, _) = self
                .transitions
                .entry((self.layer, look.layer))
                .or_insert((0, address));
            *count = count.saturating_add(1);
            if look.layer < self.layer {
                self.backward = self.backward.saturating_add(1);
            }
            self.layer = look.layer;
            self.deepest = self.deepest.max(look.layer);
        }
        Visit::Done
    }

    /// @brief Records that code of an epoch was executed again, so the
    /// candidates that are newer than it did not leave it behind.
    ///
    /// @param epoch The epoch.
    fn close(&mut self, epoch: u16) {
        for candidate in &mut self.candidates {
            candidate.returned |= candidate.id > epoch;
        }
        self.floor = self
            .candidates
            .iter()
            .filter(|candidate| !candidate.returned)
            .map(|candidate| candidate.id)
            .max()
            .unwrap_or_default();
    }

    /// @brief The last candidate since which only newer code was executed.
    ///
    /// @return Its number, or 0 if there is none.
    pub const fn floor(&self) -> u16 {
        self.floor
    }

    /// @brief Adds a candidate.
    ///
    /// @param arrival How execution arrived.
    ///
    /// @param executed Instructions executed before it.
    ///
    /// @param writer Who wrote the code.
    ///
    /// @param most Candidates that can be kept.
    ///
    /// @param stack The value of RSP.
    ///
    /// @param judge Gives the evidence that there is now, and its weight.
    ///
    /// @return Its number.
    ///
    /// @retval `Err(AnalysisLimit::Candidates)` There are no more numbers.
    pub fn add(
        &mut self,
        arrival: &Arrival,
        executed: u64,
        writer: Option<Writer>,
        most: usize,
        stack: u64,
        judge: impl FnOnce(&Candidate) -> (Vec<Evidence>, i32),
    ) -> Result<u16, AnalysisLimit> {
        let id = self.epoch.checked_add(1).ok_or(AnalysisLimit::Candidates)?;
        let mut enters = arrival.layer != arrival.from;
        if let Some(previous) = self.candidates.last_mut()
            && previous.id == self.epoch
        {
            previous.left = Some(Departure {
                instructions: executed.saturating_sub(previous.executed),
                kind: arrival.transfer.map(|transfer| transfer.kind),
            });
            enters |= previous.enters && previous.is_trampoline();
        }
        let (frames, lost) = self.frames(Layer(arrival.layer));
        let mut candidate = Candidate {
            id,
            address: arrival.address,
            layer: Layer(arrival.layer),
            from: Layer(arrival.from),
            transfer: arrival.transfer,
            executed,
            enters,
            writer: writer.map(|writer| writer.instruction),
            written: writer.map(|writer| writer.epoch),
            returned: false,
            left: None,
            evidence: Vec::new(),
            score: 0,
            snapshot: false,
            standing: Standing::Inconclusive(Doubt::Unfinished),
            before: candidate::Before {
                frames: frames.saturating_add(u32::from(arrival.starts_frame)),
                lost,
                backward: self.backward,
                deepest: self.deepest.max(arrival.layer),
                chosen: self.chosen == Some(arrival.address),
                stack,
                passed_on: false,
            },
        };
        (candidate.evidence, candidate.score) = judge(&candidate);
        let kind = arrival.transfer.map(|transfer| transfer.kind);
        // It is written down in the others now, because this one can be dropped.
        if !matches!(kind, None | Some(TransferKind::Call)) && !candidate.has(Group::Start) {
            for earlier in &mut self.candidates {
                earlier.before.passed_on |= stack >= earlier.before.stack;
            }
        }
        self.epoch = id;
        self.floor = id;
        self.candidates.push(candidate);
        if self.candidates.len() > most {
            let worst = self
                .candidates
                .iter()
                .enumerate()
                .min_by_key(|(_, candidate)| candidate.rank())
                .map(|(index, _)| index);
            if let Some(index) = worst {
                self.candidates.remove(index);
            }
            self.dropped = self.dropped.saturating_add(1);
        }
        Ok(id)
    }

    /// @brief Gives the counters of a layer.
    ///
    /// @param layer The layer.
    ///
    /// @return The counters.
    fn counters_of(&self, layer: u8) -> Counters {
        self.counters
            .get(usize::from(layer))
            .copied()
            .unwrap_or_default()
    }

    /// @brief Gives the frames of a layer.
    ///
    /// @param layer The layer.
    ///
    /// @return How many there were, and how many of them were written over.
    pub fn frames(&self, layer: Layer) -> (u32, u32) {
        let counters = self.counters_of(layer.0);
        let lost = counters.lost.saturating_add(u32::from(counters.losing));
        (counters.frames, lost)
    }

    /// @brief Gives the candidates.
    ///
    /// @return The candidates that are kept, in order.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// @brief Counts the candidates that were dropped.
    ///
    /// @return How many.
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// @brief Looks for the page of an address in the memory.
    ///
    /// @param space The memory.
    ///
    /// @param address The address.
    ///
    /// @return Nothing. The next visit finds it.
    ///
    /// @retval `Err(Full)` There is no room for its shadow.
    pub fn resolve(&mut self, space: &AddressSpace, address: u64) -> Result<(), Full> {
        // An instruction was just read from there.
        space.page_at(address).map_or(Ok(()), |version| {
            self.shadows.resolve(address >> 12, version.page)
        })
    }

    /// @brief Forgets which page is at each address, because the mappings may
    /// have changed.
    pub fn forget(&mut self) {
        self.shadows.forget();
    }

    /// @brief Makes room, and records the writes that waited for it.
    ///
    /// @param space The memory.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` There is no room to make.
    pub fn make_room(&mut self, space: &AddressSpace) -> Result<(), Full> {
        self.shadows.collect(space)?;
        for write in core::mem::take(&mut self.waiting) {
            self.record(write)?;
        }
        Ok(())
    }

    /// @brief Records what the kernel wrote for the instruction being executed.
    ///
    /// @param address Where it was written, if it was through an address.
    ///
    /// @param span What was written.
    ///
    /// @param instruction Address of the system call.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` There is no room. It is recorded when there is.
    pub fn kernel_wrote(
        &mut self,
        address: Option<u64>,
        span: PageSpan,
        instruction: u64,
    ) -> Result<(), Full> {
        self.keep(Waiting {
            number: address.map(|address| address >> 12),
            span,
            layer: self.next_layer(),
            instruction,
        })
    }

    /// @brief Records that the instruction being executed mapped an object.
    ///
    /// @param object The object.
    pub fn kernel_mapped(&mut self, object: ObjectId) {
        self.shadows.adopt(object, self.next_layer());
    }

    /// @brief Records that an object has only zeros from a position on, or
    /// nothing.
    ///
    /// @param object The object.
    ///
    /// @param from The position.
    pub fn kernel_resized(&mut self, object: ObjectId, from: u64) {
        self.shadows.cut(object, from);
    }

    /// @brief The layer of what the current code writes.
    ///
    /// @return The layer. The code of the last one cannot be executed.
    #[inline]
    const fn next_layer(&self) -> u8 {
        if self.layer < LAYER {
            self.layer.saturating_add(1)
        } else {
            LAYER
        }
    }

    /// @brief Records a write, or keeps it for later.
    ///
    /// @param write The write.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` It was kept.
    #[inline]
    fn keep(&mut self, write: Waiting) -> Result<(), Full> {
        let result = self.record(write);
        if result.is_err() {
            self.waiting.push(write);
        }
        result
    }

    /// @brief Records a write.
    ///
    /// @param write The write.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(Full)` There is no room.
    #[inline]
    fn record(&mut self, write: Waiting) -> Result<(), Full> {
        let Waiting {
            number,
            span,
            layer,
            instruction,
        } = write;
        let slot = self.shadows.written(number, &span)?;
        let mut lost = 0;
        if let Some(shadow) = self.shadows.get_mut(slot) {
            if let Some(number) = number {
                shadow.address = Some(number << 12);
            }
            lost = shadow.write(
                (span.offset, span.length),
                layer,
                (instruction, self.epoch),
                &self.frames,
            );
        }
        if lost != 0
            && let Some(counters) = self.counters.get_mut(usize::from(lost))
        {
            counters.losing = true;
        }
        if let Some(counters) = self.counters.get_mut(usize::from(layer)) {
            let length = u64::try_from(span.length).unwrap_or(u64::MAX);
            counters.written = counters.written.saturating_add(length);
        }
        Ok(())
    }

    /// @brief Gives the byte of the shadow of an address.
    ///
    /// @param space The memory.
    ///
    /// @param address The address.
    ///
    /// @return The byte. It is 0 where there is no shadow.
    pub fn byte(&self, space: &AddressSpace, address: u64) -> u8 {
        space
            .page_at(address)
            .ok()
            .and_then(|version| self.shadows.of(version.page))
            .and_then(|shadow| shadow.bytes.get(split(address).1))
            .copied()
            .unwrap_or_default()
    }

    /// @brief Gives the last instruction that wrote code of a layer in the page
    /// of an address.
    ///
    /// @param space The memory.
    ///
    /// @param address The address.
    ///
    /// @param layer The layer.
    ///
    /// @return The instruction, or `None` if nobody was seen writing.
    pub fn writer(&self, space: &AddressSpace, address: u64, layer: u8) -> Option<Writer> {
        let version = space.page_at(address).ok()?;
        self.shadows.of(version.page)?.writer(layer)
    }

    /// @brief Looks for a call that was executed just before an address. If
    /// there is one, a return to the address is not an arrival. It is the end of
    /// what was called, and whatever arrived since the call did not leave the
    /// caller behind.
    ///
    /// @param space The memory.
    ///
    /// @param address Where execution returned.
    ///
    /// @return `true` if there is one.
    pub fn return_to_call(&mut self, space: &AddressSpace, address: u64) -> bool {
        let Some(call) = self.call_before(space, address) else {
            return false;
        };
        let epoch = space
            .page_at(call)
            .ok()
            .and_then(|version| self.shadows.of(version.page))
            .map_or(0, |shadow| shadow.epoch(split(call).1));
        if epoch < self.floor {
            self.close(epoch);
        }
        true
    }

    /// @brief Finds the call that ends at an address, if it was executed.
    ///
    /// @param space The memory.
    ///
    /// @param address The address.
    ///
    /// @return The address of the call.
    fn call_before(&self, space: &AddressSpace, address: u64) -> Option<u64> {
        // E8 rel32, or FF with 2 in the middle bits of the next byte.
        CALL_SIZES.into_iter().find_map(|size| {
            let start = address.checked_sub(size)?;
            let mut code = [0; 2];
            space.peek(start, &mut code).ok()?;
            let call = match code {
                [0xe8, _] => size == 5,
                [0xff, next] => size != 5 && (next >> 3) & 7 == 2,
                _ => false,
            };
            (call && self.byte(space, start) & EXECUTED != 0).then_some(start)
        })
    }

    /// @brief Finds the bytes that were executed next to an address, without a
    /// gap.
    ///
    /// @param space The memory.
    ///
    /// @param address The address. It is one of them if it was executed.
    ///
    /// @return The first one and the first one after them. They are equal if
    /// that byte was not generated and executed.
    pub fn executed_around(&self, space: &AddressSpace, address: u64) -> (u64, u64) {
        let executed = |address| self.byte(space, address) & EXECUTED != 0;
        let mut start = address;
        let mut end = address;
        while executed(end) {
            end = end.saturating_add(1);
        }
        while end != address
            && let Some(before) = start.checked_sub(1)
            && executed(before)
        {
            start = before;
        }
        (start, end)
    }

    /// @brief Describes the layers whose code was executed.
    ///
    /// @return Them, from the image on.
    pub fn layers(&self) -> Vec<LayerSummary> {
        let mut layers: Vec<LayerSummary> = (0..)
            .zip(&self.counters)
            .map(|(layer, counters)| LayerSummary {
                layer: Layer(layer),
                written: counters.written,
                executed: counters.executed,
                frames: counters.frames,
                regions: Vec::new(),
            })
            .collect();
        let mut pages: Vec<(u64, &Shadow)> = self
            .shadows
            .iter()
            .filter_map(|shadow| Some((shadow.address?, shadow)))
            .collect();
        pages.sort_by_key(|(address, _)| *address);
        for (page, shadow) in pages {
            add_page(&mut layers, page, shadow);
        }
        layers.retain(|layer| layer.layer == Layer::IMAGE || layer.executed != 0);
        layers
    }

    /// @brief Lists the transitions between layers.
    ///
    /// @return Them, by the layer that they leave and the one that they enter.
    pub fn transitions(&self) -> Vec<Transition> {
        self.transitions
            .iter()
            .map(|(&(from, to), &(count, first))| Transition {
                from: Layer(from),
                to: Layer(to),
                count,
                first,
            })
            .collect()
    }

    /// @brief Counts the bytes that the shadow takes.
    ///
    /// @return The bytes.
    #[cfg(test)]
    pub const fn shadow_bytes(&self) -> usize {
        self.shadows.used()
    }
}

impl Hooks for Tracker {
    type Stop = Stop;
    const EVENTS: Events = Events::BEFORE.union(Events::WRITE).union(Events::TRANSFER);

    /// @brief Follows the instruction that is about to be executed.
    ///
    /// @param event The instruction.
    ///
    /// @return A stop if the session has to do something.
    #[inline]
    fn before(&mut self, event: &Before) -> ControlFlow<Stop> {
        let address = event.address;
        let length = usize::from(event.inst.length());
        // The usual case while a stub unpacks: code of the image, and no
        // candidate that it could go back from.
        let (number, offset) = split(address);
        if self.layer == 0
            && self.floor == 0
            && offset.saturating_add(length) <= PAGE_BYTES
            && self.shadows.find(number) == Place::Untracked
        {
            return ControlFlow::Continue(());
        }
        if self.is_routine(number, offset, length) {
            return ControlFlow::Continue(());
        }
        match self.visit(address, length) {
            Visit::Done => ControlFlow::Continue(()),
            _ => ControlFlow::Break(Stop::Visit { address, length }),
        }
    }

    /// @brief Records what an instruction wrote.
    ///
    /// @param event The write.
    ///
    /// @return A stop if there is no room.
    #[inline]
    fn write(&mut self, event: &Write) -> ControlFlow<Stop> {
        let layer = self.next_layer();
        let mut result = Ok(());
        let number = event.address >> 12;
        for (number, span) in [number, number.wrapping_add(1)]
            .into_iter()
            .zip(event.spans)
        {
            if let Some(span) = span {
                result = result.and(self.keep(Waiting {
                    number: Some(number),
                    span,
                    layer,
                    instruction: event.instruction,
                }));
            }
        }
        match result {
            Ok(()) => ControlFlow::Continue(()),
            Err(Full) => ControlFlow::Break(Stop::Full),
        }
    }

    /// @brief Remembers a branch.
    ///
    /// @param event The branch.
    ///
    /// @return Always to continue.
    #[inline]
    fn transfer(&mut self, event: &Transfer) -> ControlFlow<Stop> {
        self.transfer = Some(*event);
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests;
