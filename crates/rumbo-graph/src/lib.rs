//! Layout of the branch graph. Pure logic, no UI.
//!
//! - The base branch (`main`) always runs straight down lane 0 and is blue.
//! - Other lines take the first free lane and keep it, so lines never wander.
//! - A branch made on top of another one keeps on the same straight line;
//!   the color tells whose commits they are, and changes at each branch's tip.
//! - Visible branches get colors that do not repeat (while the palette
//!   lasts), and a branch keeps its color while it exists ([`assign_colors`]).
//! - A merged branch keeps a color of its own after it is deleted: the merge
//!   tells its name ([`merged_name`]).
//! - By default only local branches are drawn; [`Options::show_all`] adds
//!   remote branches and tags.
//! - Commits of branches already merged into the base are dimmed.
//! - Long straight runs of plain commits fold into one row ([`Graph::items`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

pub mod labels;

use rumbo_core::{Commit, Ref, RefKind, RepoSnapshot};

/// Which color a line or node takes. The UI resolves it to a real color per
/// theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Slot {
    /// The base branch.
    Base,
    /// A commit no branch name reaches.
    Unknown,
    /// Index into a palette of [`PALETTE_LEN`] branch colors.
    Branch(usize),
}

/// Number of branch colors the UI must provide (not counting the base blue).
pub const PALETTE_LEN: usize = 8;
/// Lanes beyond this are drawn on the last lane.
pub const MAX_LANES: usize = 32;
/// Runs of plain commits fold when at least this many would be hidden.
pub const FOLD_MIN: usize = 9;

const NONE: u32 = u32::MAX;

/// Branch name a ref stands for: local branches as they are, remote branches
/// without the remote (`origin/x` -> `x`), tags none.
pub fn branch_of(r: &Ref) -> Option<&str> {
    match r.kind {
        RefKind::Local => Some(&r.name),
        RefKind::Remote => Some(r.name.split_once('/').map_or(r.name.as_str(), |(_, b)| b)),
        RefKind::Tag => None,
    }
}

/// The branch a merge brought in, from the message the forges and git write.
/// `None` for any other message, or when it brought several.
pub fn merged_name(subject: &str) -> Option<&str> {
    let name = if let Some(rest) = subject.strip_prefix("Merge pull request #") {
        // "12 from owner/feat/x"
        let from = rest.split_once(" from ")?.1;
        from.split_whitespace().next()?.split_once('/')?.1
    } else if let Some(rest) = subject.strip_prefix("Merge branch '") {
        rest.split_once('\'')?.0
    } else if let Some(rest) = subject.strip_prefix("Merge remote-tracking branch '") {
        rest.split_once('\'')?.0.split_once('/')?.1
    } else {
        // Bitbucket: "Merged in feat/x (pull request #12)"
        subject.strip_prefix("Merged in ")?.split_once(" (")?.0
    };
    (!name.is_empty()).then_some(name)
}

/// Gives each visible branch a color.
///
/// - `saved`: colors from before, kept when possible.
/// - `existing`: every branch name that still exists; others are forgotten.
/// - `visible`: branches on screen, most important first. They get distinct
///   colors while the palette lasts; after that the least used color repeats.
/// - `touching`: pairs of branches one right on top of the other. A repeated
///   color never goes to both: on one line only the color tells them apart.
///
/// The base branch never takes a palette color.
pub fn assign_colors(
    saved: &BTreeMap<String, usize>,
    existing: &[&str],
    visible: &[&str],
    touching: &[(&str, &str)],
    base: Option<&str>,
) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> = saved
        .iter()
        .filter(|(name, color)| {
            **color < PALETTE_LEN
                && Some(name.as_str()) != base
                && existing.contains(&name.as_str())
        })
        .map(|(n, c)| (n.clone(), *c))
        .collect();
    let mut taken = [0usize; PALETTE_LEN];
    let mut needs: Vec<&str> = Vec::new();
    let mut done: HashSet<&str> = HashSet::new();
    for &name in visible {
        if Some(name) == base || !done.insert(name) {
            continue;
        }
        match out.get(name) {
            Some(&c) if taken[c] == 0 => taken[c] += 1,
            _ => needs.push(name),
        }
    }
    // Their old colors go first, so they do not count as a neighbor's.
    for name in &needs {
        out.remove(*name);
    }
    for name in needs {
        let beside: Vec<usize> = touching
            .iter()
            .filter_map(|&(a, b)| match name {
                n if n == a => out.get(b),
                n if n == b => out.get(a),
                _ => None,
            })
            .copied()
            .collect();
        let c = (0..PALETTE_LEN)
            .min_by_key(|&c| (beside.contains(&c), taken[c], c))
            .unwrap_or(0);
        taken[c] += 1;
        out.insert(name.to_string(), c);
    }
    out
}

/// What to draw.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Also draw remote branches and tags.
    pub show_all: bool,
    /// Branch colors from before ([`assign_colors`]).
    pub colors: BTreeMap<String, usize>,
}

/// How to draw one commit row. Each edge is `(lane, color slot)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Lane of the commit's node.
    pub lane: usize,
    pub slot: Slot,
    /// Lines from the top of the row into the node.
    pub incoming: Vec<(usize, Slot)>,
    /// Lines passing straight through the row.
    pub through: Vec<(usize, Slot)>,
    /// Lines from the node to the bottom of the row (one per parent).
    pub outgoing: Vec<(usize, Slot)>,
    /// The commit is on the base branch's first-parent history.
    pub on_base: bool,
    /// The commit belongs to a branch already merged into the base.
    pub dimmed: bool,
    /// Lanes whose line comes from above out of dimmed commits only: dimmed
    /// all the way down to the next commit, whatever rows it passes.
    pub dimmed_lanes: Vec<usize>,
}

/// Fills [`Row::dimmed_lanes`].
fn dim_lanes(rows: &mut [Row]) {
    let mut now: Vec<bool> = Vec::new();
    for row in rows {
        let above = row.incoming.iter().chain(&row.through);
        let dim = |l: &usize| now.get(*l).copied().unwrap_or(false);
        row.dimmed_lanes = above.map(|(l, _)| *l).filter(dim).collect();
        for &(l, _) in &row.outgoing {
            if now.len() <= l {
                now.resize(l + 1, false);
            }
            // Joining a line that passes here: whole if either is.
            let joins = row.through.iter().any(|(t, _)| *t == l);
            now[l] = row.dimmed && (!joins || now[l]);
        }
    }
}

/// One line of the list on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A commit row (index into [`Graph::rows`]).
    Row(usize),
    /// Folded rows; shown as one "N commits" row.
    Fold(Range<usize>),
}

/// Layout for the visible part of a history.
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// One per visible commit, newest first.
    pub rows: Vec<Row>,
    /// Commit index (into the snapshot's commits) of each row.
    pub commit_of: Vec<u32>,
    /// Row of each commit, if it is visible.
    row_of: Vec<u32>,
    /// Lanes needed to draw every row, at most [`MAX_LANES`].
    pub lanes_used: usize,
    /// Color of every branch that has one; save it to keep colors stable.
    pub colors: BTreeMap<String, usize>,
    /// Branches already merged into the base.
    pub merged: HashSet<String>,
    /// Refs (indices into the snapshot's refs) pointing at each commit.
    pub refs_at: HashMap<u32, Vec<u32>>,
    /// Row ranges that fold by default.
    pub folds: Vec<Range<usize>>,
    base: Option<String>,
}

impl Graph {
    pub fn new(repo: &RepoSnapshot, options: &Options) -> Self {
        let commits = &repo.commits;
        let n = commits.len();
        let index: HashMap<&str, u32> = commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i as u32))
            .collect();
        let parents: Vec<Vec<u32>> = commits
            .iter()
            .map(|c| {
                c.parents
                    .iter()
                    .filter_map(|p| index.get(p.as_str()).copied())
                    .collect()
            })
            .collect();
        let at = |id: &str| index.get(id).copied();
        let base = repo.summary.base_branch.clone();
        let current = repo.summary.current_branch.as_deref();
        let head = repo.summary.head.as_deref().and_then(at);

        let mut refs_at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, r) in repo.refs.iter().enumerate() {
            if let Some(c) = at(&r.target) {
                refs_at.entry(c).or_default().push(i as u32);
            }
        }

        // Which commits to draw: everything reachable from the chosen tips.
        let has_local = repo.refs.iter().any(|r| r.kind == RefKind::Local);
        let mut visible = vec![false; n];
        for r in &repo.refs {
            let wanted = options.show_all || !has_local || r.kind == RefKind::Local;
            if wanted && let Some(c) = at(&r.target) {
                visible[c as usize] = true;
            }
        }
        if let Some(h) = head {
            visible[h as usize] = true;
        }
        for i in 0..n {
            if visible[i] {
                for &p in &parents[i] {
                    visible[p as usize] = true;
                }
            }
        }

        // The base branch's first-parent line.
        let base_tip = rumbo_core::read::base_ref(&repo.refs).and_then(|r| at(&r.target));
        if let Some(b) = base_tip {
            visible[b as usize] = true;
            for i in b as usize..n {
                if visible[i] {
                    for &p in &parents[i] {
                        visible[p as usize] = true;
                    }
                }
            }
        }
        let mut on_base = vec![false; n];
        let mut cursor = base_tip;
        while let Some(c) = cursor {
            if on_base[c as usize] {
                break;
            }
            on_base[c as usize] = true;
            cursor = parents[c as usize].first().copied();
        }

        // Which branch each commit belongs to: the base line first, then the
        // current branch, then the other branches from newest to oldest tip.
        let mut names: Vec<String> = Vec::new();
        let mut name_id: HashMap<String, u32> = HashMap::new();
        let mut intern = |name: &str, names: &mut Vec<String>| -> u32 {
            *name_id.entry(name.to_string()).or_insert_with(|| {
                names.push(name.to_string());
                names.len() as u32 - 1
            })
        };
        let mut owner = vec![NONE; n];
        if let Some(b) = &base {
            let id = intern(b, &mut names);
            for (i, &is_base) in on_base.iter().enumerate() {
                if is_base {
                    owner[i] = id;
                }
            }
        }
        let mut claim_order: Vec<(u32, u32)> = Vec::new(); // (tip, name)
        if let (Some(cur), Some(h)) = (current, head) {
            claim_order.push((h, intern(cur, &mut names)));
        }
        let mut by_tip: Vec<(u32, RefKind, &str)> = repo
            .refs
            .iter()
            .filter_map(|r| Some((at(&r.target)?, r.kind, branch_of(r)?)))
            .collect();
        by_tip.sort_by_key(|&(tip, kind, _)| (tip, kind));
        for (tip, _, name) in by_tip {
            claim_order.push((tip, intern(name, &mut names)));
        }
        // Names from here on are of branches that no longer exist.
        let real = names.len() as u32;
        let mut merges: Vec<(u32, u32)> = Vec::new(); // (tip, name)
        for c in (0..n).filter(|&c| visible[c] && parents[c].len() == 2) {
            let tip = parents[c][1];
            if let Some(name) = merged_name(&commits[c].subject)
                && Some(name) != base.as_deref()
                && !on_base[tip as usize]
            {
                merges.push((tip, intern(name, &mut names)));
            }
        }
        // The branch each tip belongs to. Commits below a branch's tip are
        // that branch's, not of the ones made on top of it.
        let mut tip_of = vec![NONE; n];
        for &(tip, name) in claim_order.iter().chain(&merges) {
            if visible[tip as usize] && tip_of[tip as usize] == NONE {
                tip_of[tip as usize] = name;
            }
        }
        let mut claim = |tip: u32, name: u32| {
            let mut cursor = Some(tip);
            while let Some(c) = cursor {
                if owner[c as usize] != NONE || !visible[c as usize] {
                    break;
                }
                if tip_of[c as usize] != NONE && tip_of[c as usize] != name {
                    break;
                }
                owner[c as usize] = name;
                cursor = parents[c as usize].first().copied();
            }
            owner[tip as usize] == name
        };
        for &(tip, name) in claim_order.iter().chain(&merges) {
            claim(tip, name);
        }
        // Merged with a message that names no branch: a line of its own too.
        for c in (0..n).filter(|&c| visible[c]) {
            for &tip in parents[c].iter().skip(1) {
                if tip_of[tip as usize] == NONE && claim(tip, names.len() as u32) {
                    names.push(commits[tip as usize].id.clone());
                }
            }
        }

        // Colors: distinct among the branches on screen, most important first.
        let mut shown = vec![false; names.len()];
        for i in 0..n {
            if visible[i] && owner[i] != NONE {
                shown[owner[i] as usize] = true;
            }
        }
        // A branch whose tip is on screen shows its color on the label even
        // if another branch owns the commits.
        for &(tip, name) in &claim_order {
            if visible[tip as usize] {
                shown[name as usize] = true;
            }
        }
        let mut seen = HashSet::new();
        let visible_names: Vec<&str> = claim_order
            .iter()
            .filter(|(_, name)| shown[*name as usize] && seen.insert(*name))
            .map(|(_, name)| names[*name as usize].as_str())
            .collect();
        let existing: Vec<&str> = names[..real as usize].iter().map(String::as_str).collect();
        let mut touching: Vec<(&str, &str)> = Vec::new();
        let mut beside: HashMap<u32, Vec<u32>> = HashMap::new();
        for c in (0..n).filter(|&c| visible[c] && owner[c] != NONE) {
            if let Some(&p) = parents[c].first()
                && owner[p as usize] != NONE
                && owner[p as usize] != owner[c]
            {
                let (a, b) = (owner[c], owner[p as usize]);
                beside.entry(a).or_default().push(b);
                beside.entry(b).or_default().push(a);
                if a < real && b < real {
                    touching.push((&names[a as usize], &names[b as usize]));
                }
            }
        }
        // A merge's line also touches the branch it goes into.
        for c in (0..n).filter(|&c| visible[c] && owner[c] != NONE) {
            for &p in parents[c].iter().skip(1) {
                beside.entry(owner[p as usize]).or_default().push(owner[c]);
            }
        }
        let mut colors = assign_colors(
            &options.colors,
            &existing,
            &visible_names,
            &touching,
            base.as_deref(),
        );
        let mut slot_of_name: Vec<Slot> = names
            .iter()
            .map(|name| {
                if Some(name) == base.as_ref() {
                    Slot::Base
                } else {
                    colors.get(name).map_or(Slot::Unknown, |&c| Slot::Branch(c))
                }
            })
            .collect();
        // Deleted branches, oldest first so a new merge changes no color: the
        // one they had, or one from their name, but never that of a line they
        // touch or of the ones merged just before. Only the ones that had a
        // color are saved, so a long history does not fill the settings.
        let mut last: Vec<Slot> = Vec::new();
        for c in (0..n).rev() {
            let id = owner[c];
            if id == NONE || id < real || slot_of_name[id as usize] != Slot::Unknown {
                continue;
            }
            let name = &names[id as usize];
            let near: Vec<Slot> = beside
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|&b| slot_of_name.get(b as usize).copied())
                .collect();
            let saved = options.colors.get(name).copied();
            let first = saved.filter(|&c| c < PALETTE_LEN).unwrap_or_else(|| {
                let sum = |h: usize, b: u8| h.wrapping_mul(31).wrapping_add(b as usize);
                name.bytes().fold(0, sum) % PALETTE_LEN
            });
            let color = (0..PALETTE_LEN)
                .map(|i| (first + i) % PALETTE_LEN)
                .min_by_key(|&c| {
                    let c = Slot::Branch(c);
                    (near.contains(&c), saved.is_none() && last.contains(&c))
                })
                .unwrap_or(first);
            slot_of_name[id as usize] = Slot::Branch(color);
            last.push(Slot::Branch(color));
            if last.len() > 4 {
                last.remove(0);
            }
            if saved.is_some() {
                colors.insert(name.clone(), color);
            }
        }
        let slot_of = |c: u32| match owner[c as usize] {
            NONE => Slot::Unknown,
            name => slot_of_name[name as usize],
        };

        // Branches merged into the base: their tips are reachable from it.
        let mut from_base = vec![false; n];
        if let Some(b) = base_tip {
            from_base[b as usize] = true;
            for i in b as usize..n {
                if from_base[i] {
                    for &p in &parents[i] {
                        from_base[p as usize] = true;
                    }
                }
            }
        }
        let mut merged: HashSet<String> = HashSet::new();
        let mut not_merged: HashSet<&str> = HashSet::new();
        for r in &repo.refs {
            let (Some(name), Some(tip)) = (branch_of(r), at(&r.target)) else {
                continue;
            };
            if Some(name) == base.as_deref() || Some(name) == current {
                continue;
            }
            if from_base[tip as usize] {
                merged.insert(name.to_string());
            } else {
                not_merged.insert(name);
            }
        }
        merged.retain(|name| !not_merged.contains(name.as_str()));
        let merged_id: HashSet<u32> = merged
            .iter()
            .filter_map(|name| name_id_of(&names, name))
            .collect();

        let current_id = current.and_then(|c| name_id_of(&names, c));

        // Lanes.
        let mut commit_of: Vec<u32> = Vec::new();
        let mut row_of = vec![NONE; n];
        for i in 0..n {
            if visible[i] {
                row_of[i] = commit_of.len() as u32;
                commit_of.push(i as u32);
            }
        }
        // Each lane holds the commit it is heading to.
        let mut lanes: Vec<u32> = vec![NONE];
        let mut lane_slots: Vec<Slot> = vec![Slot::Base];
        let mut rows = Vec::with_capacity(commit_of.len());
        let free_lane = |lanes: &mut Vec<u32>| match lanes.iter().skip(1).position(|&l| l == NONE) {
            Some(i) => i + 1,
            None => {
                lanes.push(NONE);
                lanes.len() - 1
            }
        };
        let mut before: Vec<u32> = Vec::new();
        for &c in &commit_of {
            let ci = c as usize;
            before.clear();
            before.extend_from_slice(&lanes);
            let incoming_lanes: Vec<usize> = before
                .iter()
                .enumerate()
                .filter(|(_, h)| **h == c)
                .map(|(i, _)| i)
                .collect();
            let lane = if on_base[ci] {
                0
            } else if let Some(&i) = incoming_lanes.iter().find(|&&i| i != 0) {
                i
            } else {
                free_lane(&mut lanes)
            };
            let incoming: Vec<(usize, Slot)> = incoming_lanes
                .iter()
                .map(|&i| (i, lane_slots.get(i).copied().unwrap_or(Slot::Unknown)))
                .collect();
            for &(i, _) in &incoming {
                lanes[i] = NONE;
            }
            let slot = slot_of(c);

            let mut outgoing = Vec::with_capacity(parents[ci].len());
            for (k, &p) in parents[ci].iter().enumerate() {
                let edge = if k == 0 { slot } else { slot_of(p) };
                let parent_on_base = on_base[p as usize];
                // The first parent continues straight down the commit's own
                // lane, even when another line already heads to the same
                // parent: lines meet at the parent, not before.
                let own = k == 0 && lanes[lane] == NONE && !(lane == 0 && !parent_on_base);
                if !own && let Some(i) = lanes.iter().position(|&h| h == p) {
                    outgoing.push((i, edge));
                    continue;
                }
                let target = if own {
                    lane
                } else if parent_on_base && lanes[0] == NONE {
                    0
                } else {
                    free_lane(&mut lanes)
                };
                lanes[target] = p;
                if lane_slots.len() < lanes.len() {
                    lane_slots.resize(lanes.len(), Slot::Unknown);
                }
                lane_slots[target] = edge;
                outgoing.push((target, edge));
            }

            let through = before
                .iter()
                .enumerate()
                .filter(|&(i, h)| {
                    *h != NONE
                        && !incoming.iter().any(|(l, _)| *l == i)
                        && lanes.get(i).is_some_and(|a| a == h)
                })
                .map(|(i, _)| (i, lane_slots.get(i).copied().unwrap_or(Slot::Unknown)))
                .collect();

            while lanes.len() > 1 && lanes.last() == Some(&NONE) {
                lanes.pop();
            }
            lane_slots.truncate(lanes.len().max(1));
            let own = owner[ci];
            let dimmed = !on_base[ci]
                && Some(own) != current_id
                && (merged_id.contains(&own) || ((own == NONE || own >= real) && from_base[ci]));
            rows.push(Row {
                lane,
                slot,
                incoming,
                through,
                outgoing,
                on_base: on_base[ci],
                dimmed,
                dimmed_lanes: Vec::new(),
            });
        }
        dim_lanes(&mut rows);

        let lanes_used = rows
            .iter()
            .flat_map(|r| {
                r.through
                    .iter()
                    .chain(&r.outgoing)
                    .chain(&r.incoming)
                    .map(|(l, _)| *l)
                    .chain([r.lane])
            })
            .max()
            .map_or(1, |m| m + 1)
            .min(MAX_LANES);

        let mut graph = Self {
            rows,
            commit_of,
            row_of,
            lanes_used,
            colors,
            merged,
            refs_at,
            folds: Vec::new(),
            base,
        };
        graph.folds = graph.find_folds(commits, head);
        graph
    }

    /// Row of commit number `commit`, if it is drawn.
    pub fn row_of(&self, commit: usize) -> Option<usize> {
        match self.row_of.get(commit) {
            Some(&r) if r != NONE => Some(r as usize),
            _ => None,
        }
    }

    /// Color slot of a branch name.
    pub fn slot(&self, branch: Option<&str>) -> Slot {
        match branch {
            None => Slot::Unknown,
            Some(b) if Some(b) == self.base.as_deref() => Slot::Base,
            Some(b) => self
                .colors
                .get(b)
                .map_or(Slot::Unknown, |&c| Slot::Branch(c)),
        }
    }

    /// Runs of plain commits on one lane: no refs, one parent, nothing
    /// joining or leaving. The first and last commit of a run stay visible.
    fn find_folds(&self, commits: &[Commit], head: Option<u32>) -> Vec<Range<usize>> {
        let plain = |r: usize| {
            let row = &self.rows[r];
            let c = self.commit_of[r];
            commits[c as usize].parents.len() == 1
                && Some(c) != head
                && !self.refs_at.contains_key(&c)
                && row.incoming.len() == 1
                && row.incoming[0].0 == row.lane
                && row.outgoing.len() == 1
                && row.outgoing[0].0 == row.lane
        };
        let mut folds = Vec::new();
        let mut r = 0;
        while r < self.rows.len() {
            if !plain(r) {
                r += 1;
                continue;
            }
            let start = r;
            let lane = self.rows[r].lane;
            while r < self.rows.len() && plain(r) && self.rows[r].lane == lane {
                r += 1;
            }
            // Keep the first and the last commit of the run.
            if r - start >= FOLD_MIN + 2 {
                folds.push(start + 1..r - 1);
            }
        }
        folds
    }

    /// The list to show: rows, with folds closed unless their start row is in
    /// `expanded`.
    pub fn items(&self, expanded: &HashSet<usize>) -> Vec<Item> {
        let mut items = Vec::with_capacity(self.rows.len());
        let mut next = 0;
        for fold in &self.folds {
            items.extend((next..fold.start).map(Item::Row));
            if expanded.contains(&fold.start) {
                items.extend(fold.clone().map(Item::Row));
            } else {
                items.push(Item::Fold(fold.clone()));
            }
            next = fold.end;
        }
        items.extend((next..self.rows.len()).map(Item::Row));
        items
    }

    /// The fold that hides `row`, if any.
    pub fn fold_of(&self, row: usize) -> Option<&Range<usize>> {
        let i = self.folds.partition_point(|f| f.end <= row);
        self.folds.get(i).filter(|f| f.contains(&row))
    }
}

fn name_id_of(names: &[String], name: &str) -> Option<u32> {
    names.iter().position(|n| n == name).map(|p| p as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rumbo_core::RepoSummary;

    /// `(id, parents)`, newest first, plus refs `(name, kind, target)`.
    fn repo(
        commits: &[(&str, &[&str])],
        refs: &[(&str, RefKind, &str)],
        current: &str,
    ) -> RepoSnapshot {
        let refs: Vec<Ref> = refs
            .iter()
            .map(|(name, kind, target)| Ref {
                name: name.to_string(),
                kind: *kind,
                target: target.to_string(),
            })
            .collect();
        let head = refs
            .iter()
            .find(|r| r.kind == RefKind::Local && r.name == current)
            .map(|r| r.target.clone());
        RepoSnapshot {
            summary: RepoSummary {
                current_branch: Some(current.to_string()),
                base_branch: refs
                    .iter()
                    .any(|r| r.name == "main")
                    .then(|| "main".to_string()),
                head,
                ..Default::default()
            },
            commits: commits
                .iter()
                .enumerate()
                .map(|(i, (id, parents))| Commit {
                    id: id.to_string(),
                    parents: parents.iter().map(|p| p.to_string()).collect(),
                    subject: format!("commit {id}"),
                    author: "Test".into(),
                    email: String::new(),
                    time: 1_000 - i as u64,
                })
                .collect(),
            refs,
            changes: Vec::new(),
            work: Default::default(),
        }
    }

    use RefKind::{Local, Remote, Tag};

    fn lanes(graph: &Graph) -> Vec<usize> {
        graph.rows.iter().map(|r| r.lane).collect()
    }

    fn graph(r: &RepoSnapshot) -> Graph {
        Graph::new(r, &Options::default())
    }

    #[test]
    fn linear_history_stays_on_lane_zero() {
        let r = repo(
            &[("c", &["b"]), ("b", &["a"]), ("a", &[])],
            &[("main", Local, "c")],
            "main",
        );
        let g = graph(&r);
        assert_eq!(lanes(&g), [0, 0, 0]);
        assert_eq!(g.lanes_used, 1);
        assert!(
            g.rows
                .iter()
                .all(|row| row.on_base && row.slot == Slot::Base && !row.dimmed)
        );
        assert_eq!(g.rows[0].outgoing, [(0, Slot::Base)]);
        assert!(g.rows[0].incoming.is_empty());
        assert_eq!(g.rows[1].incoming, [(0, Slot::Base)]);
        assert!(g.rows[2].outgoing.is_empty());
    }

    #[test]
    fn branch_and_merge_use_a_second_lane() {
        // a - b ------- m (main)
        //      \       /
        //       f1 - f2 (feature)
        let r = repo(
            &[
                ("m", &["b", "f2"]),
                ("f2", &["f1"]),
                ("f1", &["b"]),
                ("b", &["a"]),
                ("a", &[]),
            ],
            &[("feature", Local, "f2"), ("main", Local, "m")],
            "main",
        );
        let g = graph(&r);
        let feature = g.slot(Some("feature"));
        assert_eq!(feature, Slot::Branch(0));
        assert_eq!(lanes(&g), [0, 1, 1, 0, 0]);
        assert_eq!(g.lanes_used, 2);
        assert_eq!(g.rows[0].outgoing, [(0, Slot::Base), (1, feature)]);
        assert_eq!(g.rows[1].slot, feature);
        assert_eq!(g.rows[2].slot, feature, "f1 belongs to feature too");
        assert!(!g.rows[1].on_base);
        // The base line passes beside the feature commits.
        assert_eq!(g.rows[1].through, [(0, Slot::Base)]);
        // f1 keeps its lane down to b, where both lines meet.
        assert_eq!(g.rows[2].outgoing, [(1, feature)]);
        assert_eq!(g.rows[3].incoming, [(0, Slot::Base), (1, feature)]);
        // Feature is merged into main, so it is dimmed.
        assert!(g.merged.contains("feature"));
        assert!(g.rows[1].dimmed && g.rows[2].dimmed);
        assert!(!g.rows[0].dimmed);
        // Its line too, from its first commit down to where it started.
        let dim: Vec<_> = g.rows.iter().map(|r| r.dimmed_lanes.clone()).collect();
        assert_eq!(dim, [vec![], vec![], vec![1], vec![1], vec![]]);
    }

    #[test]
    fn open_branches_get_distinct_colors_and_lanes() {
        let r = repo(
            &[
                ("x2", &["x1"]),
                ("y2", &["y1"]),
                ("x1", &["a"]),
                ("y1", &["a"]),
                ("a", &[]),
            ],
            &[
                ("main", Local, "a"),
                ("one", Local, "x2"),
                ("two", Local, "y2"),
            ],
            "main",
        );
        let g = graph(&r);
        let (one, two) = (g.slot(Some("one")), g.slot(Some("two")));
        assert_ne!(one, two);
        assert_eq!(lanes(&g), [1, 2, 1, 2, 0]);
        assert_eq!(g.lanes_used, 3);
        assert_eq!([g.rows[0].slot, g.rows[2].slot], [one, one]);
        assert_eq!([g.rows[1].slot, g.rows[3].slot], [two, two]);
        assert_eq!(g.rows[1].through, [(1, one)]);
        // Each branch runs down its own lane until it meets the base.
        assert_eq!(g.rows[2].outgoing, [(1, one)]);
        assert_eq!(g.rows[3].outgoing, [(2, two)]);
        assert_eq!(g.rows[4].incoming, [(1, one), (2, two)]);
        assert!(g.rows[4].on_base);
        assert!(g.merged.is_empty());
        assert!(g.rows.iter().all(|r| !r.dimmed));
    }

    #[test]
    fn repeated_colors_never_touch() {
        let names: Vec<String> = (0..12).map(|i| format!("b{i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        // Each one made on top of the next; the ninth would repeat color 0.
        let mut touching: Vec<(&str, &str)> = names.windows(2).map(|w| (w[0], w[1])).collect();
        touching.push(("b8", "b0"));
        let mut saved = BTreeMap::new();
        for _ in 0..3 {
            saved = assign_colors(&saved, &names, &names, &touching, None);
            for (a, b) in &touching {
                assert_ne!(saved[*a], saved[*b], "{a} and {b}");
            }
        }
    }

    #[test]
    fn stacked_branches_share_a_straight_line_in_their_own_colors() {
        // main - one - two - three, each made on top of the one before.
        let r = repo(
            &[
                ("t2", &["t1"]),
                ("t1", &["w1"]),
                ("w1", &["o1"]),
                ("o1", &["a"]),
                ("a", &[]),
            ],
            &[
                ("main", Local, "a"),
                ("one", Local, "o1"),
                ("two", Local, "w1"),
                ("three", Local, "t2"),
            ],
            "three",
        );
        let g = graph(&r);
        let [one, two, three] = ["one", "two", "three"].map(|b| g.slot(Some(b)));
        assert_eq!(lanes(&g), [1, 1, 1, 1, 0]);
        let slots: Vec<Slot> = g.rows.iter().map(|r| r.slot).collect();
        assert_eq!(slots, [three, three, two, one, Slot::Base]);
        // The line is each branch's color down to the next branch's tip.
        assert_eq!(g.rows[1].outgoing, [(1, three)]);
        assert_eq!(g.rows[2].incoming, [(1, three)]);
        assert_eq!(g.rows[2].outgoing, [(1, two)]);
        assert_eq!(g.rows[3].incoming, [(1, two)]);
        assert_eq!(g.lanes_used, 2);
    }

    #[test]
    fn deleted_branches_keep_a_color_of_their_own() {
        // one - two - three, merged one by one into develop and deleted;
        // "extra" was made on top of two and still exists.
        let mut r = repo(
            &[
                ("m3", &["m2", "t"]),
                ("m2", &["m1", "w"]),
                ("m1", &["a", "o"]),
                ("t", &["w"]),
                ("e", &["w"]),
                ("w", &["o"]),
                ("o", &["a"]),
                ("a", &[]),
            ],
            &[
                ("main", Local, "a"),
                ("develop", Local, "m3"),
                ("extra", Local, "e"),
            ],
            "develop",
        );
        r.commits[0].subject = "Something else".into();
        r.commits[1].subject = "Merge pull request #2 from me/feat/two".into();
        r.commits[2].subject = "Merge branch 'one' into develop".into();
        let g = graph(&r);
        let slots: Vec<Slot> = g.rows.iter().map(|r| r.slot).collect();
        let (three, extra, two, one) = (slots[3], slots[4], slots[5], slots[6]);
        assert_eq!(extra, g.slot(Some("extra")));
        assert!(![three, two, one].contains(&Slot::Unknown));
        for (a, b) in [(three, two), (extra, two), (two, one), (three, one)] {
            assert_ne!(a, b);
        }
        assert!(![three, two, one].contains(&g.slot(Some("develop"))));
        // The line of each merge has its branch's color.
        assert_eq!(g.rows[1].outgoing[1].1, two);
        assert_eq!(g.rows[2].outgoing[1].1, one);
        // Only what had a color before is saved.
        assert_eq!(g.colors.len(), 2);
        let had = |c| [("feat/two".to_string(), c)].into_iter().collect();
        let free = (0..PALETTE_LEN)
            .rev()
            .find(|&c| !slots.contains(&Slot::Branch(c)));
        let colors: BTreeMap<String, usize> = had(free.unwrap());
        let g = Graph::new(
            &r,
            &Options {
                colors: colors.clone(),
                ..Default::default()
            },
        );
        assert_eq!(g.rows[5].slot, Slot::Branch(free.unwrap()));
        assert_eq!(g.colors.get("feat/two"), colors.get("feat/two"));
    }

    #[test]
    fn merging_a_living_branch_does_not_cut_it() {
        // develop was merged into "mine" and went on.
        let mut r = repo(
            &[
                ("d2", &["d1"]),
                ("x", &["a", "d1"]),
                ("d1", &["a"]),
                ("a", &[]),
            ],
            &[
                ("main", Local, "a"),
                ("develop", Local, "d2"),
                ("mine", Local, "x"),
            ],
            "mine",
        );
        for subject in ["Merge branch 'develop' into mine", "Bring it in"] {
            r.commits[1].subject = subject.into();
            let g = graph(&r);
            assert_eq!(g.rows[2].slot, g.slot(Some("develop")), "{subject}");
        }
    }

    #[test]
    fn reads_the_branch_of_a_merge() {
        for (subject, name) in [
            ("Merge pull request #1 from me/fix/KAN-5", Some("fix/KAN-5")),
            ("Merge branch 'feat/x' into 'main'", Some("feat/x")),
            ("Merge remote-tracking branch 'origin/x'", Some("x")),
            ("Merged in feat/x (pull request #3)", Some("feat/x")),
            ("Merge branches 'a' and 'b'", None),
            ("Merge the two lists", None),
        ] {
            assert_eq!(merged_name(subject), name, "{subject}");
        }
    }

    #[test]
    fn two_branches_on_the_same_one_meet_at_it() {
        let r = repo(
            &[("x", &["d"]), ("y", &["d"]), ("d", &["a"]), ("a", &[])],
            &[
                ("main", Local, "a"),
                ("develop", Local, "d"),
                ("x", Local, "x"),
                ("y", Local, "y"),
            ],
            "x",
        );
        let g = graph(&r);
        assert_eq!(lanes(&g), [1, 2, 1, 0]);
        assert_eq!(g.rows[2].slot, g.slot(Some("develop")));
        assert_eq!(g.rows[2].incoming.len(), 2);
    }

    #[test]
    fn a_branch_without_own_commits_still_gets_a_color() {
        // "other" points at the same commit as the current branch.
        let r = repo(
            &[("x", &["a"]), ("a", &[])],
            &[
                ("main", Local, "a"),
                ("mine", Local, "x"),
                ("other", Local, "x"),
            ],
            "mine",
        );
        let g = graph(&r);
        assert_ne!(g.slot(Some("other")), Slot::Unknown);
        assert_ne!(g.slot(Some("other")), g.slot(Some("mine")));
    }

    #[test]
    fn remote_base_branch_is_the_base_line() {
        let r = repo(
            &[("x", &["a"]), ("a", &[])],
            &[("origin/main", Remote, "a"), ("mine", Local, "x")],
            "mine",
        );
        let mut r = r;
        r.summary.base_branch = Some("main".into());
        let g = graph(&r);
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.rows[1].slot, Slot::Base);
        assert!(g.rows[1].on_base);
    }

    #[test]
    fn remote_branches_and_tags_only_with_show_all() {
        let r = repo(
            &[("r1", &["a"]), ("t1", &["a"]), ("a", &[])],
            &[
                ("main", Local, "a"),
                ("origin/topic", Remote, "r1"),
                ("v1", Tag, "t1"),
            ],
            "main",
        );
        let g = graph(&r);
        assert_eq!(g.rows.len(), 1);
        assert_eq!(g.row_of(2), Some(0));
        assert_eq!(g.row_of(0), None);
        let all = Graph::new(
            &r,
            &Options {
                show_all: true,
                ..Default::default()
            },
        );
        assert_eq!(all.rows.len(), 3);
        // The remote branch is named without its remote.
        assert_eq!(all.rows[0].slot, all.slot(Some("topic")));
        assert_ne!(all.rows[0].slot, Slot::Unknown);
    }

    #[test]
    fn colors_are_kept_and_never_repeat_while_the_palette_lasts() {
        let saved: BTreeMap<String, usize> = [
            ("a".to_string(), 3),
            ("b".to_string(), 3),
            ("gone".to_string(), 1),
        ]
        .into_iter()
        .collect();
        let out = assign_colors(
            &saved,
            &["a", "b", "c", "main"],
            &["a", "b", "c", "main"],
            &[],
            Some("main"),
        );
        assert_eq!(out.get("a"), Some(&3), "a keeps its color");
        assert_ne!(out.get("b"), Some(&3), "b may not repeat a's color");
        assert!(!out.contains_key("gone"), "deleted branches are forgotten");
        assert!(!out.contains_key("main"), "main is always blue");
        let used: HashSet<usize> = ["a", "b", "c"].iter().map(|n| out[*n]).collect();
        assert_eq!(used.len(), 3);
        // Assigning again with the result changes nothing.
        assert_eq!(
            assign_colors(&out, &["a", "b", "c"], &["c", "b", "a"], &[], None),
            out
        );

        // Past the palette, colors repeat as little as possible.
        let names: Vec<String> = (0..PALETTE_LEN + 2).map(|i| format!("b{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let many = assign_colors(&BTreeMap::new(), &refs, &refs, &[], None);
        let mut counts = [0; PALETTE_LEN];
        for c in many.values() {
            counts[*c] += 1;
        }
        assert!(counts.iter().all(|&c| (1..=2).contains(&c)));
    }

    #[test]
    fn saved_colors_survive_a_new_graph() {
        let r = repo(
            &[("x", &["a"]), ("a", &[])],
            &[("main", Local, "a"), ("one", Local, "x")],
            "main",
        );
        let options = Options {
            colors: [("one".to_string(), 5)].into_iter().collect(),
            ..Default::default()
        };
        let g = Graph::new(&r, &options);
        assert_eq!(g.slot(Some("one")), Slot::Branch(5));
        assert_eq!(g.colors.get("one"), Some(&5));
    }

    #[test]
    fn long_straight_runs_fold() {
        // 15 plain commits on main between two tagged ones.
        let ids: Vec<String> = (0..17).map(|i| format!("c{i}")).collect();
        let parents: Vec<Vec<&str>> = (0..17)
            .map(|i| {
                if i + 1 < 17 {
                    vec![ids[i + 1].as_str()]
                } else {
                    vec![]
                }
            })
            .collect();
        let commits: Vec<(&str, &[&str])> = ids
            .iter()
            .zip(&parents)
            .map(|(id, p)| (id.as_str(), p.as_slice()))
            .collect();
        let r = repo(
            &commits,
            &[("main", Local, "c0"), ("v1", Tag, "c16")],
            "main",
        );
        let g = graph(&r);
        // c0 has refs; c1..c15 are plain (c16 has a tag and no parent).
        assert_eq!(g.folds.len(), 1);
        assert_eq!(g.folds[0], 2..15);
        let items = g.items(&HashSet::new());
        assert_eq!(items.len(), 17 - 13 + 1);
        assert_eq!(items[2], Item::Fold(2..15));
        assert_eq!(g.fold_of(5), Some(&(2..15)));
        assert_eq!(g.fold_of(1), None);
        let open = g.items(&[2].into_iter().collect());
        assert_eq!(open.len(), 17);
        assert!(open.iter().all(|i| matches!(i, Item::Row(_))));
    }

    #[test]
    fn short_runs_do_not_fold() {
        let r = repo(
            &[("c", &["b"]), ("b", &["a"]), ("a", &[])],
            &[("main", Local, "c")],
            "main",
        );
        assert!(graph(&r).folds.is_empty());
    }

    #[test]
    fn branch_of_strips_the_remote() {
        let r = |name: &str, kind| Ref {
            name: name.into(),
            kind,
            target: String::new(),
        };
        assert_eq!(branch_of(&r("origin/feature", Remote)), Some("feature"));
        assert_eq!(branch_of(&r("feature/x", Local)), Some("feature/x"));
        assert_eq!(branch_of(&r("v1.0", Tag)), None);
    }

    #[test]
    fn empty_history_has_one_lane() {
        let g = graph(&RepoSnapshot::default());
        assert!(g.rows.is_empty());
        assert_eq!(g.lanes_used, 1);
        assert!(g.items(&HashSet::new()).is_empty());
    }
}
