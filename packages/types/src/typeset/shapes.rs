//! Sets of array shapes, one box of dimension intervals at a time.

use std::collections::BTreeMap;

use crate::interval::{Domain, Intervals, Num, Openness};
use crate::{ArrayDimension, ArrayDimensions};

/// A box of array dimensions: one interval set per axis.
type Dims = Vec<Intervals>;

pub(super) fn axis_full() -> Intervals {
    Intervals::range(
        Domain::Discrete,
        Some((Num::Int(0), Openness::Closed)),
        None,
    )
}

fn box_intersect(a: &Dims, b: &Dims) -> Option<Dims> {
    let result: Dims = a.iter().zip(b).map(|(x, y)| x.intersect(y)).collect();
    (!result.iter().any(Intervals::is_empty)).then_some(result)
}

/// The parts of `piece` outside `hole`, as disjoint boxes.
fn box_subtract(piece: &Dims, hole: &Dims) -> Vec<Dims> {
    let mut rest = piece.clone();
    let mut result = Vec::new();
    for (axis, cut) in hole.iter().enumerate() {
        let Some(current) = rest.get(axis).cloned() else {
            break;
        };
        let mut outside = rest.clone();
        if let Some(slot) = outside.get_mut(axis) {
            *slot = current.intersect(&cut.complement());
        }
        if !outside.iter().any(Intervals::is_empty) {
            result.push(outside);
        }
        if let Some(slot) = rest.get_mut(axis) {
            *slot = current.intersect(cut);
        }
        if rest.iter().any(Intervals::is_empty) {
            break;
        }
    }
    result
}

/// A set of array shapes. Ranks absent from `ranks` are all in or all out.
#[derive(Clone, Debug)]
pub struct Shapes {
    default: bool,
    ranks: BTreeMap<usize, Vec<Dims>>,
}

impl Shapes {
    pub(super) const fn none() -> Self {
        Self {
            default: false,
            ranks: BTreeMap::new(),
        }
    }

    pub(super) const fn all() -> Self {
        Self {
            default: true,
            ranks: BTreeMap::new(),
        }
    }

    pub(super) fn of_rank(rank: usize, dims: Dims) -> Self {
        Self {
            default: false,
            ranks: BTreeMap::from([(rank, vec![dims])]),
        }
    }

    fn boxes(&self, rank: usize) -> Vec<Dims> {
        self.ranks.get(&rank).map_or_else(
            || {
                if self.default {
                    vec![vec![axis_full(); rank]]
                } else {
                    Vec::new()
                }
            },
            Clone::clone,
        )
    }

    pub(super) fn intersect(&self, other: &Self) -> Self {
        let ranks = self
            .ranks
            .keys()
            .chain(other.ranks.keys())
            .map(|&rank| {
                let theirs = other.boxes(rank);
                let boxes = self
                    .boxes(rank)
                    .iter()
                    .flat_map(|a| theirs.iter().filter_map(|b| box_intersect(a, b)))
                    .collect();
                (rank, boxes)
            })
            .collect();
        Self {
            default: self.default && other.default,
            ranks,
        }
    }

    pub(super) fn complement(&self) -> Self {
        let ranks = self
            .ranks
            .iter()
            .map(|(&rank, holes)| {
                let mut pieces = vec![vec![axis_full(); rank]];
                for hole in holes {
                    pieces = pieces
                        .iter()
                        .flat_map(|piece| box_subtract(piece, hole))
                        .collect();
                }
                (rank, pieces)
            })
            .collect();
        Self {
            default: !self.default,
            ranks,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        !self.default && self.ranks.values().all(Vec::is_empty)
    }

    /// Whether an array with these dimensions is in the set.
    pub fn contains(&self, dimensions: &[usize]) -> bool {
        let point: Dims = dimensions
            .iter()
            .map(|&length| {
                let length = i128::try_from(length).unwrap_or(i128::MAX);
                let end = Some((Num::Int(length), Openness::Closed));
                Intervals::range(Domain::Discrete, end, end)
            })
            .collect();
        self.boxes(dimensions.len())
            .iter()
            .any(|dims| box_intersect(dims, &point).is_some())
    }
}

pub(super) fn axis(dimension: ArrayDimension) -> Intervals {
    let length = |value: usize| Num::Int(i128::try_from(value).unwrap_or(i128::MAX));
    match dimension {
        ArrayDimension::Any => axis_full(),
        ArrayDimension::Exact(value) => {
            let end = Some((length(value), Openness::Closed));
            Intervals::range(Domain::Discrete, end, end)
        }
        ArrayDimension::Exclusive(value) => axis_full().intersect(&Intervals::range(
            Domain::Discrete,
            None,
            Some((length(value), Openness::Open)),
        )),
    }
}

/// The shapes named by the dimension part of an array specifier.
pub fn shapes(dimensions: Option<&ArrayDimensions>) -> Shapes {
    match dimensions {
        None | Some(ArrayDimensions::Wild) => Shapes::all(),
        Some(ArrayDimensions::Rank(rank)) => Shapes::of_rank(*rank, vec![axis_full(); *rank]),
        Some(ArrayDimensions::Ranks(dimensions)) => Shapes::of_rank(
            dimensions.len(),
            dimensions.iter().copied().map(axis).collect(),
        ),
    }
}
