//! Fill-reducing ordering of the stiffness matrix: nested dissection on the node graph.
//!
//! Sparse Cholesky creates new non-zeros ("fill") in the factor L. How much depends on the
//! order in which the equations are eliminated. Nested dissection (George 1973, "Nested
//! dissection of a regular finite element mesh", SIAM J. Numer. Anal. 10(2):345–363;
//! George & Liu 1981, "Computer Solution of Large Sparse Positive Definite Systems", ch. 8)
//! finds a small set of nodes (a separator) that cuts the mesh into two halves, orders
//! both halves first (recursively, the same way) and the separator last. Fill then cannot
//! cross between the halves. For 3D meshes this gives O(n^(4/3)) non-zeros in L, against
//! the larger fill of minimum-degree orderings on big models (Davis 2006, "Direct Methods
//! for Sparse Linear Systems", SIAM, ch. 7.6 and 7.7).
//!
//! Separators are found geometrically, by coordinate bisection (Miller, Teng, Thurston &
//! Vavasis 1998, "Geometric separators for finite-element meshes", SIAM J. Sci. Comput.
//! 19(2)): the nodes of a piece are sorted along X, Y and Z and cut at several shares
//! around the middle (see [`CUT_SHARES`]). The separator of a cut is a minimum vertex cover
//! of the edges across it (König's theorem, by Hopcroft–Karp matching), the way METIS turns
//! an edge cut into a vertex separator (Karypis & Kumar 1998, "A fast and high quality
//! multilevel scheme for partitioning irregular graphs", SIAM J. Sci. Comput. 20(1)); the
//! cut with the smallest separator for its balance is kept. Pieces that fall apart are
//! ordered as separate components; small pieces (at most [`LEAF_NODES`] nodes) are ordered
//! by approximate minimum degree (Amestoy, Davis & Duff 1996, faer's `amd`), as METIS does
//! on its leaves.
//!
//! Measured on the speed models of `simplesim-bench` (bracket and NAFEMS LE10, Tet10), this
//! gives 1.6 to 1.8 times fewer entries in L than faer's default ordering (AMD on the whole
//! matrix) at 270 k to 480 k equations and 1.8 to 2.2 times fewer at 830 k to 940 k, and
//! about as few as METIS 5's nested dissection (within 2 %); the table is in the pull request
//! for issue #64.
//!
//! The ordering is per node: the free equations of a node stay together, so the factor
//! keeps the 3 × 3 block structure of the stiffness matrix.

use faer::dyn_stack::{MemBuffer, MemStack};
use faer::sparse::SymbolicSparseColMatRef;
use faer::sparse::linalg::amd;
use simplesim_core::run::Point;

/// Pieces with at most this many nodes are not cut further but ordered by minimum degree.
pub const LEAF_NODES: usize = 64;

/// The node graph: two nodes are neighbours when they share an element. Compressed rows:
/// the neighbours of node `v` are `adj[xadj[v]..xadj[v + 1]]` (sorted, without `v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeGraph {
    /// Start of each node's neighbour list in `adj`; length `n + 1`.
    pub xadj: Vec<usize>,
    /// Neighbour lists, one after another.
    pub adj: Vec<usize>,
}

impl NodeGraph {
    /// Builds the graph of `n_nodes` nodes from element connectivity (`nn` nodes per
    /// element, elements one after another in `conn`). Every index in `conn` must be
    /// below `n_nodes`.
    pub fn from_elements(conn: &[usize], nn: usize, n_nodes: usize) -> Self {
        // Elements around each node (compressed rows).
        let mut start = vec![0usize; n_nodes + 1];
        for &v in conn {
            start[v + 1] += 1;
        }
        for i in 0..n_nodes {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut elems = vec![0usize; conn.len()];
        for (e, nodes) in conn.chunks(nn.max(1)).enumerate() {
            for &v in nodes {
                elems[fill[v]] = e;
                fill[v] += 1;
            }
        }
        // Neighbours: the nodes of those elements, each once (marker array).
        let mut mark = vec![usize::MAX; n_nodes];
        let mut xadj = Vec::with_capacity(n_nodes + 1);
        let mut adj = Vec::new();
        xadj.push(0);
        for v in 0..n_nodes {
            mark[v] = v;
            let first = adj.len();
            for &e in &elems[start[v]..start[v + 1]] {
                for &w in &conn[e * nn..e * nn + nn] {
                    if mark[w] != v {
                        mark[w] = v;
                        adj.push(w);
                    }
                }
            }
            adj[first..].sort_unstable();
            xadj.push(adj.len());
        }
        Self { xadj, adj }
    }

    /// The graph with every two nodes of each of `groups` made neighbours too. Every index
    /// must be below the number of nodes.
    pub fn joined<'a>(self, groups: impl Iterator<Item = &'a [usize]>) -> Self {
        let n = self.len();
        let mut more: Vec<Vec<usize>> = vec![Vec::new(); n];
        for group in groups {
            for &v in group {
                more[v].extend_from_slice(group);
            }
        }
        self.with_neighbours(more)
    }

    fn with_neighbours(self, more: Vec<Vec<usize>>) -> Self {
        let mut out = Self {
            xadj: vec![0],
            adj: Vec::with_capacity(self.adj.len()),
        };
        for (v, mut list) in more.into_iter().enumerate() {
            if list.is_empty() {
                out.adj.extend_from_slice(self.neighbours(v));
            } else {
                list.extend_from_slice(self.neighbours(v));
                list.sort_unstable();
                list.dedup();
                out.adj.extend(list.into_iter().filter(|w| *w != v));
            }
            out.xadj.push(out.adj.len());
        }
        out
    }

    /// The graph with stars added: the nodes of `middle` become neighbours of each other and of every node
    /// of `round`, but those of `round` not of each other. Every index must be below the number of nodes.
    pub fn starred<'a>(
        self,
        stars: impl Iterator<Item = (std::ops::Range<usize>, &'a [usize])>,
    ) -> Self {
        let mut more: Vec<Vec<usize>> = vec![Vec::new(); self.len()];
        for (middle, round) in stars {
            for m in middle.clone() {
                more[m].extend(middle.clone().chain(round.iter().copied()));
            }
            for &r in round {
                more[r].extend(middle.clone());
            }
        }
        self.with_neighbours(more)
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.xadj.len().saturating_sub(1)
    }

    /// True when the graph has no nodes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn neighbours(&self, v: usize) -> &[usize] {
        &self.adj[self.xadj[v]..self.xadj[v + 1]]
    }
}

/// Orders the nodes with `active[v]` true by nested dissection (see the module
/// documentation) and returns them in elimination order. Inactive nodes (those with no
/// free equation) are left out; they are not in the matrix. `coords` and `active` are
/// indexed like the graph.
pub fn nested_dissection(graph: &NodeGraph, coords: &[Point], active: &[bool]) -> Vec<usize> {
    // Each axis's coordinates in one array: the sorts in `bisect` compare the same numbers
    // as `coords[v][axis]`, so they give the same order, read from memory in a row.
    let axes: [Vec<f64>; 3] = std::array::from_fn(|k| coords.iter().map(|c| c[k]).collect());
    dissect(graph, active, |nodes, lab, label, scratch| {
        // The piece's own graph, made once for its components and its cut.
        let piece = Piece::new(graph, nodes, lab, label, scratch);
        let parts = piece.components();
        if parts.len() > 1 {
            Split::Apart(
                parts
                    .into_iter()
                    .map(|part| part.into_iter().map(|i| nodes[i]).collect())
                    .collect(),
            )
        } else {
            Split::Cut(bisect(&piece, &axes, nodes, scratch))
        }
    })
}

/// How a piece is split: into its connected components when it has fallen apart, else by
/// a cut.
enum Split {
    /// The connected components, each in breadth-first order.
    Apart(Vec<Vec<usize>>),
    /// A cut of a connected piece.
    Cut(Cut),
}

/// The body of [`nested_dissection`], with the split of a piece of more than
/// [`LEAF_NODES`] nodes given as `split(nodes, label of the piece, labels, scratch)`.
fn dissect(
    graph: &NodeGraph,
    active: &[bool],
    mut split: impl FnMut(&[usize], usize, &[usize], &mut Scratch) -> Split,
) -> Vec<usize> {
    let n = graph.len();
    let all: Vec<usize> = (0..n).filter(|&v| active[v]).collect();
    let mut order = vec![0usize; all.len()];
    // `label[v]` names the piece node v is in; only nodes of the same piece are neighbours
    // while that piece is cut. Inactive nodes keep usize::MAX and are never visited.
    let mut label = vec![usize::MAX; n];
    let mut next_label = 0usize;
    for &v in &all {
        label[v] = next_label;
    }
    // Work list: (nodes of a piece, its label, first position in `order`).
    let mut stack: Vec<(Vec<usize>, usize, usize)> = vec![(all, next_label, 0)];
    next_label += 1;
    let mut scratch = Scratch::new(n);
    while let Some((nodes, lab, at)) = stack.pop() {
        if nodes.len() <= LEAF_NODES {
            let ordered = minimum_degree(graph, &nodes, lab, &label, &mut scratch);
            order[at..at + ordered.len()].copy_from_slice(&ordered);
            continue;
        }
        let (a, b, sep) = match split(&nodes, lab, &label, &mut scratch) {
            Split::Apart(parts) => {
                // A piece that has fallen apart: its components need no separator.
                let mut pos = at;
                for part in parts {
                    let len = part.len();
                    for &v in &part {
                        label[v] = next_label;
                    }
                    stack.push((part, next_label, pos));
                    next_label += 1;
                    pos += len;
                }
                continue;
            }
            Split::Cut(cut) => cut,
        };
        if a.is_empty() || b.is_empty() {
            // Nothing to gain from cutting (every node is on the separator): order it whole.
            let ordered = minimum_degree(graph, &nodes, lab, &label, &mut scratch);
            order[at..at + ordered.len()].copy_from_slice(&ordered);
            continue;
        }
        let sep_at = at + a.len() + b.len();
        order[sep_at..sep_at + sep.len()].copy_from_slice(&sep);
        for &v in &sep {
            // The separator is ordered; it no longer joins the halves.
            label[v] = usize::MAX;
        }
        let b_at = at + a.len();
        for (part, pos) in [(a, at), (b, b_at)] {
            for &v in &part {
                label[v] = next_label;
            }
            stack.push((part, next_label, pos));
            next_label += 1;
        }
    }
    order
}

/// Work arrays indexed by node, reused across pieces.
struct Scratch {
    /// Position of a node in the current piece, or usize::MAX.
    local: Vec<usize>,
    /// Side of the current cut: 0 = first half, 1 = second half.
    side: Vec<u8>,
}

impl Scratch {
    fn new(n: usize) -> Self {
        Self {
            local: vec![usize::MAX; n],
            side: vec![0; n],
        }
    }
}

/// Where a piece may be cut along an axis, as a share of its nodes: from the middle
/// outwards, so that of two equally good cuts the more even one wins.
const CUT_SHARES: [f64; 9] = [0.5, 0.45, 0.55, 0.4, 0.6, 0.35, 0.65, 0.3, 0.7];

/// A cut of a piece: (first side, second side, separator), the sides without the
/// separator nodes.
type Cut = (Vec<usize>, Vec<usize>, Vec<usize>);

/// Cuts a connected piece in two by a plane across one axis. Each axis and each share of
/// [`CUT_SHARES`] is tried; the cut kept has the smallest separator relative to its
/// balance (`|S| / (4 a b)`, with a and b the shares of the nodes on each side, so an even
/// cut is not penalised). Returns (first side, second side, separator), the sides without
/// the separator nodes.
///
/// The piece's own graph is made once, in positions within the piece (0 to n − 1, the
/// order of `nodes`), so the three axes and the nine cuts read small arrays instead of the
/// whole mesh's. The sorts, cuts and covers are the same as with the whole graph, so the
/// result is the same (test `the_piece_graph_gives_the_same_order`).
fn bisect(piece: &Piece, axes: &[Vec<f64>; 3], nodes: &[usize], scratch: &mut Scratch) -> Cut {
    let n = nodes.len();
    // Best so far: (score, positions sorted along its axis, cut position, separator as
    // positions).
    let mut best: Option<(f64, Vec<usize>, usize, Vec<usize>)> = None;
    let mut lo = vec![0usize; n];
    let mut hi = vec![0usize; n];
    let mut rank = vec![0usize; n];
    let mut key_of = vec![0.0f64; n];
    let mut right_of = vec![usize::MAX; n];
    for key in axes {
        for (k, &v) in key_of.iter_mut().zip(nodes) {
            *k = key[v];
        }
        // Positions 0..n stand for `nodes` in order, with the same keys: the same sort
        // as sorting `nodes` by `key`.
        let mut sorted: Vec<usize> = (0..n).collect();
        sorted.sort_unstable_by(|&p, &q| key_of[p].total_cmp(&key_of[q]));
        for (r, &i) in sorted.iter().enumerate() {
            rank[i] = r;
        }
        // Lowest and highest rank among each node's neighbours in the piece: a node left
        // of a cut touches the right side when `hi >= cut`, and the other way round.
        for (r, &i) in sorted.iter().enumerate() {
            let (mut l, mut h) = (r, r);
            for &w in piece.neighbours(i) {
                let rw = rank[w];
                l = l.min(rw);
                h = h.max(rw);
            }
            lo[r] = l;
            hi[r] = h;
        }
        let mut improved = None;
        for share in CUT_SHARES {
            let cut = ((n as f64 * share).round() as usize).clamp(1, n - 1);
            let sep = cut_cover(piece, &sorted, cut, &lo, &hi, &rank, &mut right_of);
            let a = cut as f64 / n as f64;
            let score = sep.len() as f64 / (4.0 * a * (1.0 - a));
            let current = improved
                .as_ref()
                .map(|(s, _, _): &(f64, usize, Vec<usize>)| *s)
                .or(best.as_ref().map(|b| b.0));
            if current.is_none_or(|c| score < c) {
                improved = Some((score, cut, sep));
            }
        }
        if let Some((score, cut, sep)) = improved {
            best = Some((score, sorted, cut, sep));
        }
    }
    let Some((_, sorted, cut, sep)) = best else {
        return (Vec::new(), Vec::new(), nodes.to_vec());
    };
    // `side` 2 marks the separator.
    for (r, &i) in sorted.iter().enumerate() {
        scratch.side[nodes[i]] = u8::from(r >= cut);
    }
    let sep: Vec<usize> = sep.iter().map(|&i| nodes[i]).collect();
    for &v in &sep {
        scratch.side[v] = 2;
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for &i in &sorted {
        let v = nodes[i];
        match scratch.side[v] {
            0 => a.push(v),
            1 => b.push(v),
            _ => {}
        }
    }
    (a, b, sep)
}

/// The graph of one piece, in positions within the piece (0 to n − 1, the order of its
/// nodes): the neighbours of position `i` are `adj[xadj[i]..xadj[i + 1]]`, in the order of
/// the node graph.
struct Piece {
    xadj: Vec<usize>,
    adj: Vec<usize>,
}

impl Piece {
    /// The graph of the piece `nodes` (label `lab`): the neighbours of each node that are
    /// in the piece.
    fn new(
        graph: &NodeGraph,
        nodes: &[usize],
        lab: usize,
        label: &[usize],
        scratch: &mut Scratch,
    ) -> Self {
        for (i, &v) in nodes.iter().enumerate() {
            scratch.local[v] = i;
        }
        let mut xadj = Vec::with_capacity(nodes.len() + 1);
        let mut adj = Vec::new();
        xadj.push(0);
        for &v in nodes {
            for &w in graph.neighbours(v) {
                if label[w] == lab {
                    adj.push(scratch.local[w]);
                }
            }
            xadj.push(adj.len());
        }
        for &v in nodes {
            scratch.local[v] = usize::MAX;
        }
        Self { xadj, adj }
    }

    fn len(&self) -> usize {
        self.xadj.len() - 1
    }

    fn neighbours(&self, i: usize) -> &[usize] {
        &self.adj[self.xadj[i]..self.xadj[i + 1]]
    }

    /// The connected components (breadth-first search from each position not yet reached,
    /// in order), as positions.
    fn components(&self) -> Vec<Vec<usize>> {
        let n = self.len();
        let mut seen = vec![false; n];
        let mut parts = Vec::new();
        for s in 0..n {
            if seen[s] {
                continue;
            }
            let mut part = vec![s];
            seen[s] = true;
            let mut head = 0;
            while head < part.len() {
                let v = part[head];
                head += 1;
                for &w in self.neighbours(v) {
                    if !seen[w] {
                        seen[w] = true;
                        part.push(w);
                    }
                }
            }
            parts.push(part);
        }
        parts
    }
}

/// The smallest set of nodes that covers every edge across a cut: a minimum vertex cover
/// of the bipartite graph of cut edges, which by König's theorem has the size of a
/// maximum matching (Hopcroft & Karp 1973, "An n^5/2 algorithm for maximum matchings in
/// bipartite graphs", SIAM J. Comput. 2(4)). Removing it leaves no edge between the two
/// sides, so it is a vertex separator; METIS forms its separators the same way (Karypis
/// & Kumar 1998, section 5). `piece` is the piece's graph in positions, `sorted` its
/// positions in rank order, `cut` the first rank of the second side, `rank[i]` the rank
/// of position i, `lo`/`hi` the neighbour rank range of each rank (see [`bisect`]).
/// `right_of` is scratch space of the piece's size holding usize::MAX, and is left so.
/// Returns the cover as positions.
fn cut_cover(
    piece: &Piece,
    sorted: &[usize],
    cut: usize,
    lo: &[usize],
    hi: &[usize],
    rank: &[usize],
    right_of: &mut [usize],
) -> Vec<usize> {
    const NONE: usize = usize::MAX;
    // Left: first-side nodes touching the second side; right: the other way round.
    let left: Vec<usize> = (0..cut).filter(|&r| hi[r] >= cut).collect();
    let mut right = Vec::new();
    for r in cut..sorted.len() {
        if lo[r] < cut {
            right_of[r - cut] = right.len();
            right.push(r);
        }
    }
    let mut ptr = Vec::with_capacity(left.len() + 1);
    let mut edges = Vec::new();
    ptr.push(0);
    for &r in &left {
        for &w in piece.neighbours(sorted[r]) {
            if rank[w] >= cut {
                edges.push(right_of[rank[w] - cut]);
            }
        }
        ptr.push(edges.len());
    }
    for &r in &right {
        right_of[r - cut] = NONE;
    }
    let (nl, nr) = (left.len(), right.len());
    let mut mate_l = vec![NONE; nl];
    let mut mate_r = vec![NONE; nr];
    // Greedy start, then Hopcroft-Karp phases: a breadth-first search layers the left
    // nodes from the free ones; depth-first searches along the layers find a maximal set
    // of shortest augmenting paths.
    for u in 0..nl {
        if let Some(&w) = edges[ptr[u]..ptr[u + 1]]
            .iter()
            .find(|&&w| mate_r[w] == NONE)
        {
            mate_l[u] = w;
            mate_r[w] = u;
        }
    }
    let mut dist = vec![NONE; nl];
    let mut next = vec![0usize; nl];
    let mut queue = Vec::with_capacity(nl);
    let mut path = Vec::new();
    loop {
        queue.clear();
        for u in 0..nl {
            dist[u] = if mate_l[u] == NONE {
                queue.push(u);
                0
            } else {
                NONE
            };
        }
        let mut found = false;
        let mut head = 0;
        while head < queue.len() {
            let u = queue[head];
            head += 1;
            for &w in &edges[ptr[u]..ptr[u + 1]] {
                match mate_r[w] {
                    NONE => found = true,
                    u2 if dist[u2] == NONE => {
                        dist[u2] = dist[u] + 1;
                        queue.push(u2);
                    }
                    _ => {}
                }
            }
        }
        if !found {
            break;
        }
        next[..nl].copy_from_slice(&ptr[..nl]);
        for start in 0..nl {
            if mate_l[start] != NONE {
                continue;
            }
            path.clear();
            path.push(start);
            while let Some(&u) = path.last() {
                if next[u] == ptr[u + 1] {
                    dist[u] = NONE; // dead end: not visited again in this phase
                    path.pop();
                    continue;
                }
                let w = edges[next[u]];
                next[u] += 1;
                match mate_r[w] {
                    NONE => {
                        // Augment: flip the matching along the path.
                        let mut w = w;
                        while let Some(x) = path.pop() {
                            let before = mate_l[x];
                            mate_l[x] = w;
                            mate_r[w] = x;
                            w = before;
                        }
                    }
                    u2 if dist[u2] != NONE && dist[u2] == dist[u] + 1 => path.push(u2),
                    _ => {}
                }
            }
        }
    }
    // König: Z = nodes reachable from free left nodes by alternating paths; the cover is
    // (left not in Z) and (right in Z).
    let mut in_z_l = vec![false; nl];
    let mut in_z_r = vec![false; nr];
    queue.clear();
    for u in 0..nl {
        if mate_l[u] == NONE {
            in_z_l[u] = true;
            queue.push(u);
        }
    }
    let mut head = 0;
    while head < queue.len() {
        let u = queue[head];
        head += 1;
        for &w in &edges[ptr[u]..ptr[u + 1]] {
            if !in_z_r[w] {
                in_z_r[w] = true;
                let u2 = mate_r[w];
                if u2 != NONE && !in_z_l[u2] {
                    in_z_l[u2] = true;
                    queue.push(u2);
                }
            }
        }
    }
    let mut cover: Vec<usize> = (0..nl)
        .filter(|&u| !in_z_l[u])
        .map(|u| sorted[left[u]])
        .collect();
    cover.extend((0..nr).filter(|&w| in_z_r[w]).map(|w| sorted[right[w]]));
    cover
}

/// Orders a small piece by approximate minimum degree on its own subgraph. Falls back to
/// the given order if AMD cannot run (it only fails on allocation or size limits).
fn minimum_degree(
    graph: &NodeGraph,
    nodes: &[usize],
    lab: usize,
    label: &[usize],
    scratch: &mut Scratch,
) -> Vec<usize> {
    let m = nodes.len();
    if m <= 2 {
        return nodes.to_vec();
    }
    for (i, &v) in nodes.iter().enumerate() {
        scratch.local[v] = i;
    }
    let mut col_ptr = Vec::with_capacity(m + 1);
    let mut row_idx = Vec::new();
    col_ptr.push(0);
    for &v in nodes {
        let first = row_idx.len();
        for &w in graph.neighbours(v) {
            if label[w] == lab {
                row_idx.push(scratch.local[w]);
            }
        }
        row_idx[first..].sort_unstable();
        col_ptr.push(row_idx.len());
    }
    for &v in nodes {
        scratch.local[v] = usize::MAX;
    }
    let nnz = row_idx.len();
    let mut perm = vec![0usize; m];
    let mut perm_inv = vec![0usize; m];
    let ok = (|| {
        let pattern = SymbolicSparseColMatRef::new_checked(m, m, &col_ptr, None, &row_idx);
        let mut mem = MemBuffer::try_new(amd::order_scratch::<usize>(m, nnz)).ok()?;
        amd::order(
            &mut perm,
            &mut perm_inv,
            pattern,
            amd::Control::default(),
            MemStack::new(&mut mem),
        )
        .ok()
    })()
    .is_some();
    if !ok {
        return nodes.to_vec();
    }
    perm.iter().map(|&i| nodes[i]).collect()
}

/// Numbers the equations node after node in `node_order`: the `n_free[v]` free
/// equations of node v get consecutive numbers, so a node's equations stay together.
/// Returns the number of each degree of freedom (`3 * node + direction`; `None` if not
/// free) and the count. `None` if the order misses a node with free equations or lists a
/// node twice (an internal error).
pub fn number_equations(
    node_order: &[usize],
    n_free: &[usize],
) -> Option<(Vec<Option<usize>>, usize)> {
    let mut eq = vec![None; 3 * n_free.len()];
    let mut seen = vec![false; n_free.len()];
    let mut n_eq = 0;
    for &node in node_order {
        if std::mem::replace(seen.get_mut(node)?, true) {
            return None;
        }
        for k in 0..n_free[node].min(3) {
            eq[3 * node + k] = Some(n_eq);
            n_eq += 1;
        }
    }
    let complete = n_free.iter().zip(&seen).all(|(&f, &s)| s || f == 0);
    complete.then_some((eq, n_eq))
}

/// The cut of a piece as it was made before #247 (on the whole node graph), to check that
/// [`bisect`] gives the same orders.
#[cfg(test)]
mod reference {
    #![allow(clippy::too_many_arguments)]
    use super::{CUT_SHARES, NodeGraph, Scratch, Split};
    use simplesim_core::run::Point;

    /// Nested dissection as it was before #247: components and cuts on the whole graph.
    pub(super) fn nested_dissection(
        graph: &NodeGraph,
        coords: &[Point],
        active: &[bool],
    ) -> Vec<usize> {
        super::dissect(graph, active, |nodes, lab, label, scratch| {
            let parts = components(graph, nodes, lab, label, scratch);
            if parts.len() > 1 {
                Split::Apart(parts)
            } else {
                Split::Cut(bisect(graph, coords, nodes, lab, label, scratch))
            }
        })
    }

    /// The connected components of a piece (breadth-first search).
    pub(super) fn components(
        graph: &NodeGraph,
        nodes: &[usize],
        lab: usize,
        label: &[usize],
        scratch: &mut Scratch,
    ) -> Vec<Vec<usize>> {
        // `local` marks visited nodes here.
        let mut parts = Vec::new();
        for &s in nodes {
            if scratch.local[s] != usize::MAX {
                continue;
            }
            let mut part = vec![s];
            scratch.local[s] = 0;
            let mut head = 0;
            while head < part.len() {
                let v = part[head];
                head += 1;
                for &w in graph.neighbours(v) {
                    if label[w] == lab && scratch.local[w] == usize::MAX {
                        scratch.local[w] = 0;
                        part.push(w);
                    }
                }
            }
            parts.push(part);
        }
        for &v in nodes {
            scratch.local[v] = usize::MAX;
        }
        parts
    }

    /// Cuts a connected piece in two by a plane across one axis. Each axis and each share of
    /// [`CUT_SHARES`] is tried; the cut kept has the smallest separator relative to its
    /// balance (`|S| / (4 a b)`, with a and b the shares of the nodes on each side, so an even
    /// cut is not penalised). Returns (first side, second side, separator), the sides without
    /// the separator nodes.
    pub(super) fn bisect(
        graph: &NodeGraph,
        coords: &[Point],
        nodes: &[usize],
        lab: usize,
        label: &[usize],
        scratch: &mut Scratch,
    ) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
        let n = nodes.len();
        // Best so far: (score, nodes sorted along its axis, cut position, separator).
        let mut best: Option<(f64, Vec<usize>, usize, Vec<usize>)> = None;
        let mut lo = vec![0usize; n];
        let mut hi = vec![0usize; n];
        for axis in 0..3 {
            let mut sorted = nodes.to_vec();
            sorted.sort_unstable_by(|&p, &q| coords[p][axis].total_cmp(&coords[q][axis]));
            for (r, &v) in sorted.iter().enumerate() {
                scratch.local[v] = r;
            }
            // Lowest and highest rank among each node's neighbours in the piece: a node left
            // of a cut touches the right side when `hi >= cut`, and the other way round.
            for (r, &v) in sorted.iter().enumerate() {
                let (mut l, mut h) = (r, r);
                for &w in graph.neighbours(v) {
                    if label[w] == lab {
                        let rw = scratch.local[w];
                        l = l.min(rw);
                        h = h.max(rw);
                    }
                }
                lo[r] = l;
                hi[r] = h;
            }
            let mut improved = None;
            for share in CUT_SHARES {
                let cut = ((n as f64 * share).round() as usize).clamp(1, n - 1);
                let sep = cut_cover(graph, &sorted, cut, &lo, &hi, lab, label, &scratch.local);
                let a = cut as f64 / n as f64;
                let score = sep.len() as f64 / (4.0 * a * (1.0 - a));
                let current = improved
                    .as_ref()
                    .map(|(s, _, _): &(f64, usize, Vec<usize>)| *s)
                    .or(best.as_ref().map(|b| b.0));
                if current.is_none_or(|c| score < c) {
                    improved = Some((score, cut, sep));
                }
            }
            for &v in &sorted {
                scratch.local[v] = usize::MAX;
            }
            if let Some((score, cut, sep)) = improved {
                best = Some((score, sorted, cut, sep));
            }
        }
        let Some((_, sorted, cut, sep)) = best else {
            return (Vec::new(), Vec::new(), nodes.to_vec());
        };
        // `side` 2 marks the separator.
        for (r, &v) in sorted.iter().enumerate() {
            scratch.side[v] = u8::from(r >= cut);
        }
        for &v in &sep {
            scratch.side[v] = 2;
        }
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for &v in &sorted {
            match scratch.side[v] {
                0 => a.push(v),
                1 => b.push(v),
                _ => {}
            }
        }
        (a, b, sep)
    }

    /// The smallest set of nodes that covers every edge across a cut: a minimum vertex cover
    /// of the bipartite graph of cut edges, which by König's theorem has the size of a
    /// maximum matching (Hopcroft & Karp 1973, "An n^5/2 algorithm for maximum matchings in
    /// bipartite graphs", SIAM J. Comput. 2(4)). Removing it leaves no edge between the two
    /// sides, so it is a vertex separator; METIS forms its separators the same way (Karypis
    /// & Kumar 1998, section 5). `sorted` is the piece in rank order, `cut` the first rank of
    /// the second side, `rank[v]` the rank of node v, `lo`/`hi` the neighbour rank range
    /// of each rank (see [`bisect`]).
    #[allow(clippy::too_many_arguments)]
    fn cut_cover(
        graph: &NodeGraph,
        sorted: &[usize],
        cut: usize,
        lo: &[usize],
        hi: &[usize],
        lab: usize,
        label: &[usize],
        rank: &[usize],
    ) -> Vec<usize> {
        const NONE: usize = usize::MAX;
        // Left: first-side nodes touching the second side; right: the other way round.
        let left: Vec<usize> = (0..cut).filter(|&r| hi[r] >= cut).collect();
        let mut right_of = vec![NONE; sorted.len() - cut];
        let mut right = Vec::new();
        for r in cut..sorted.len() {
            if lo[r] < cut {
                right_of[r - cut] = right.len();
                right.push(r);
            }
        }
        let mut ptr = Vec::with_capacity(left.len() + 1);
        let mut edges = Vec::new();
        ptr.push(0);
        for &r in &left {
            for &w in graph.neighbours(sorted[r]) {
                if label[w] == lab && rank[w] >= cut {
                    edges.push(right_of[rank[w] - cut]);
                }
            }
            ptr.push(edges.len());
        }
        let (nl, nr) = (left.len(), right.len());
        let mut mate_l = vec![NONE; nl];
        let mut mate_r = vec![NONE; nr];
        // Greedy start, then Hopcroft-Karp phases: a breadth-first search layers the left
        // nodes from the free ones; depth-first searches along the layers find a maximal set
        // of shortest augmenting paths.
        for u in 0..nl {
            if let Some(&w) = edges[ptr[u]..ptr[u + 1]]
                .iter()
                .find(|&&w| mate_r[w] == NONE)
            {
                mate_l[u] = w;
                mate_r[w] = u;
            }
        }
        let mut dist = vec![NONE; nl];
        let mut next = vec![0usize; nl];
        let mut queue = Vec::with_capacity(nl);
        let mut path = Vec::new();
        loop {
            queue.clear();
            for u in 0..nl {
                dist[u] = if mate_l[u] == NONE {
                    queue.push(u);
                    0
                } else {
                    NONE
                };
            }
            let mut found = false;
            let mut head = 0;
            while head < queue.len() {
                let u = queue[head];
                head += 1;
                for &w in &edges[ptr[u]..ptr[u + 1]] {
                    match mate_r[w] {
                        NONE => found = true,
                        u2 if dist[u2] == NONE => {
                            dist[u2] = dist[u] + 1;
                            queue.push(u2);
                        }
                        _ => {}
                    }
                }
            }
            if !found {
                break;
            }
            next[..nl].copy_from_slice(&ptr[..nl]);
            for start in 0..nl {
                if mate_l[start] != NONE {
                    continue;
                }
                path.clear();
                path.push(start);
                while let Some(&u) = path.last() {
                    if next[u] == ptr[u + 1] {
                        dist[u] = NONE; // dead end: not visited again in this phase
                        path.pop();
                        continue;
                    }
                    let w = edges[next[u]];
                    next[u] += 1;
                    match mate_r[w] {
                        NONE => {
                            // Augment: flip the matching along the path.
                            let mut w = w;
                            while let Some(x) = path.pop() {
                                let before = mate_l[x];
                                mate_l[x] = w;
                                mate_r[w] = x;
                                w = before;
                            }
                        }
                        u2 if dist[u2] != NONE && dist[u2] == dist[u] + 1 => path.push(u2),
                        _ => {}
                    }
                }
            }
        }
        // König: Z = nodes reachable from free left nodes by alternating paths; the cover is
        // (left not in Z) and (right in Z).
        let mut in_z_l = vec![false; nl];
        let mut in_z_r = vec![false; nr];
        queue.clear();
        for u in 0..nl {
            if mate_l[u] == NONE {
                in_z_l[u] = true;
                queue.push(u);
            }
        }
        let mut head = 0;
        while head < queue.len() {
            let u = queue[head];
            head += 1;
            for &w in &edges[ptr[u]..ptr[u + 1]] {
                if !in_z_r[w] {
                    in_z_r[w] = true;
                    let u2 = mate_r[w];
                    if u2 != NONE && !in_z_l[u2] {
                        in_z_l[u2] = true;
                        queue.push(u2);
                    }
                }
            }
        }
        let mut cover: Vec<usize> = (0..nl)
            .filter(|&u| !in_z_l[u])
            .map(|u| sorted[left[u]])
            .collect();
        cover.extend((0..nr).filter(|&w| in_z_r[w]).map(|w| sorted[right[w]]));
        cover
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A grid of nx × ny × nz nodes, each joined to its 26 neighbours (like hexahedra).
    fn grid(nx: usize, ny: usize, nz: usize) -> (NodeGraph, Vec<Point>) {
        let id = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
        let mut conn = Vec::new();
        for k in 0..nz - 1 {
            for j in 0..ny - 1 {
                for i in 0..nx - 1 {
                    for (a, b, c) in [
                        (0, 0, 0),
                        (1, 0, 0),
                        (0, 1, 0),
                        (1, 1, 0),
                        (0, 0, 1),
                        (1, 0, 1),
                        (0, 1, 1),
                        (1, 1, 1),
                    ] {
                        conn.push(id(i + a, j + b, k + c));
                    }
                }
            }
        }
        let mut coords = vec![[0.0; 3]; nx * ny * nz];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    coords[id(i, j, k)] = [i as f64, j as f64, k as f64];
                }
            }
        }
        (NodeGraph::from_elements(&conn, 8, nx * ny * nz), coords)
    }

    /// Number of non-zeros in the Cholesky factor of the node graph's matrix (diagonal
    /// included) when eliminated in `order`, by symbolic elimination with the quotient
    /// rule: eliminating v joins all its remaining neighbours (George & Liu 1981, ch. 5).
    fn fill(graph: &NodeGraph, order: &[usize]) -> usize {
        let n = graph.len();
        let mut pos = vec![0usize; n];
        for (i, &v) in order.iter().enumerate() {
            pos[v] = i;
        }
        // Column structure of L (rows below the diagonal), built column by column via the
        // elimination tree: struct(L_j) = adj(j) later ∪ struct(L_c) for children c.
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut total = 0;
        for j in 0..n {
            let v = order[j];
            let mut s: Vec<usize> = graph
                .neighbours(v)
                .iter()
                .map(|&w| pos[w])
                .filter(|&p| p > j)
                .collect();
            for &c in &children[j] {
                s.extend(cols[c].iter().copied().filter(|&p| p > j));
            }
            s.sort_unstable();
            s.dedup();
            total += s.len() + 1;
            if let Some(&parent) = s.first() {
                children[parent].push(j);
            }
            cols[j] = s;
        }
        total
    }

    /// A small pseudo-random number generator (64-bit linear congruential, Knuth's MMIX
    /// constants), so the tests are the same on every run.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// A random tetrahedral mesh on a jittered nx × ny × nz grid (each cube cut into six
    /// tetrahedra, some cubes left out so pieces fall apart), with some coordinates
    /// rounded so that many nodes share a coordinate (ties in the sorts), and a random
    /// set of inactive nodes.
    fn random_mesh(
        seed: u64,
        nx: usize,
        ny: usize,
        nz: usize,
    ) -> (NodeGraph, Vec<Point>, Vec<bool>) {
        let mut rng = Lcg(seed);
        let id = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
        let n = nx * ny * nz;
        let mut coords = vec![[0.0; 3]; n];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let mut p = [i as f64, j as f64, k as f64];
                    if rng.below(3) > 0 {
                        for c in &mut p {
                            *c += (rng.below(1000) as f64 - 500.0) * 1e-4;
                        }
                    }
                    coords[id(i, j, k)] = p;
                }
            }
        }
        let tets = [
            [0, 1, 3, 7],
            [0, 3, 2, 7],
            [0, 2, 6, 7],
            [0, 6, 4, 7],
            [0, 4, 5, 7],
            [0, 5, 1, 7],
        ];
        let mut conn = Vec::new();
        for k in 0..nz - 1 {
            for j in 0..ny - 1 {
                for i in 0..nx - 1 {
                    if rng.below(10) == 0 {
                        continue;
                    }
                    let c = |b: usize| id(i + (b & 1), j + ((b >> 1) & 1), k + ((b >> 2) & 1));
                    for t in tets {
                        conn.extend(t.iter().map(|&b| c(b)));
                    }
                }
            }
        }
        let active = (0..n).map(|_| rng.below(8) != 0).collect();
        (NodeGraph::from_elements(&conn, 4, n), coords, active)
    }

    #[test]
    fn the_piece_graph_gives_the_same_order() {
        // The cut on the piece's own graph (#247) against the cut on the whole graph.
        let mut most_pieces = 0;
        for (seed, (nx, ny, nz)) in [
            (1, (9, 7, 5)),
            (2, (12, 12, 12)),
            (3, (30, 4, 3)),
            (4, (16, 9, 11)),
        ] {
            let (graph, coords, active) = random_mesh(seed, nx, ny, nz);
            let now = nested_dissection(&graph, &coords, &active);
            let before = reference::nested_dissection(&graph, &coords, &active);
            assert_eq!(now, before, "seed {seed}");
            // How many pieces the whole mesh is in (holes and inactive nodes split it).
            let all: Vec<usize> = (0..graph.len()).filter(|&v| active[v]).collect();
            let mut label = vec![usize::MAX; graph.len()];
            for &v in &all {
                label[v] = 0;
            }
            let mut scratch = Scratch::new(graph.len());
            let pieces = Piece::new(&graph, &all, 0, &label, &mut scratch)
                .components()
                .len();
            most_pieces = most_pieces.max(pieces);
        }
        // The meshes test the path for a piece that has fallen apart too.
        assert!(most_pieces > 1, "no random mesh falls apart");
        // And on the regular grid, where most coordinates tie.
        let (graph, coords) = grid(13, 11, 9);
        let active = vec![true; graph.len()];
        let before = reference::nested_dissection(&graph, &coords, &active);
        assert_eq!(nested_dissection(&graph, &coords, &active), before);
    }

    #[test]
    fn graph_from_elements() {
        // Two triangles sharing an edge: 0-1-2 and 1-2-3.
        let g = NodeGraph::from_elements(&[0, 1, 2, 1, 2, 3], 3, 4);
        assert_eq!(g.neighbours(0), &[1, 2]);
        assert_eq!(g.neighbours(1), &[0, 2, 3]);
        assert_eq!(g.neighbours(3), &[1, 2]);
    }

    #[test]
    fn order_is_a_permutation_of_the_active_nodes() {
        let (g, x) = grid(12, 9, 7);
        let mut active = vec![true; g.len()];
        for v in (0..g.len()).step_by(5) {
            active[v] = false;
        }
        let order = nested_dissection(&g, &x, &active);
        let mut seen = vec![false; g.len()];
        for &v in &order {
            assert!(active[v] && !seen[v]);
            seen[v] = true;
        }
        assert_eq!(order.len(), active.iter().filter(|&&a| a).count());
    }

    #[test]
    fn equations_of_a_node_stay_together() {
        // Node 1 has two free equations (a roller), node 2 none.
        let n_free = [3, 2, 0, 3];
        let (eq, n_eq) = number_equations(&[3, 1, 0], &n_free).unwrap();
        assert_eq!(n_eq, 8);
        assert_eq!(&eq[9..12], &[Some(0), Some(1), Some(2)]);
        assert_eq!(&eq[3..6], &[Some(3), Some(4), None]);
        assert_eq!(&eq[0..3], &[Some(5), Some(6), Some(7)]);
        assert_eq!(&eq[6..9], &[None, None, None]);
        // A node order that misses a node with free equations, or repeats one, is refused.
        assert!(number_equations(&[3, 1], &n_free).is_none());
        assert!(number_equations(&[3, 1, 0, 0], &n_free).is_none());
        assert!(number_equations(&[3, 1, 0, 9], &n_free).is_none());
    }

    #[test]
    fn nested_dissection_order_numbers_every_equation_once() {
        let (g, x) = grid(10, 8, 6);
        let mut n_free = vec![3; g.len()];
        for v in (0..g.len()).step_by(7) {
            n_free[v] = v % 3; // some held fully, some by rollers
        }
        let active: Vec<bool> = n_free.iter().map(|&f| f > 0).collect();
        let order = nested_dissection(&g, &x, &active);
        let (eq, n_eq) = number_equations(&order, &n_free).unwrap();
        assert_eq!(n_eq, n_free.iter().sum::<usize>());
        let mut numbers: Vec<usize> = eq.iter().flatten().copied().collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (0..n_eq).collect::<Vec<_>>());
        // Each node's equations are consecutive.
        for v in 0..g.len() {
            let e: Vec<usize> = eq[3 * v..3 * v + 3].iter().flatten().copied().collect();
            assert!(e.windows(2).all(|w| w[1] == w[0] + 1));
        }
    }

    #[test]
    fn nested_dissection_fills_less_than_natural_order() {
        let (g, x) = grid(20, 20, 20);
        let active = vec![true; g.len()];
        let natural: Vec<usize> = (0..g.len()).collect();
        let nd = nested_dissection(&g, &x, &active);
        let (f_nat, f_nd) = (fill(&g, &natural), fill(&g, &nd));
        // Natural (banded) order: about n × n^(2/3); nested dissection: far less.
        assert!(
            (f_nd as f64) < 0.6 * f_nat as f64,
            "nested dissection {f_nd}, natural {f_nat}"
        );
    }

    #[test]
    fn falls_apart_into_components() {
        // Two separate grids side by side: every node is still ordered exactly once.
        let (g1, x1) = grid(8, 8, 8);
        let n1 = g1.len();
        let mut conn = Vec::new();
        for v in 0..n1 {
            for &w in g1.neighbours(v) {
                conn.extend_from_slice(&[v, w, v + n1, w + n1]);
            }
        }
        let g = NodeGraph::from_elements(&conn, 2, 2 * n1);
        let mut x = x1.clone();
        x.extend(x1.iter().map(|p| [p[0] + 100.0, p[1], p[2]]));
        let order = nested_dissection(&g, &x, &vec![true; 2 * n1]);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..2 * n1).collect::<Vec<_>>());
    }
}
