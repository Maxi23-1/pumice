//! Which set of mods to try next. Pure functions: the whole state is the list of answers so far,
//! so a search can stop and go on days later, and the same answers always lead to the same place.

use std::collections::BTreeSet;

pub type Set = BTreeSet<usize>;

/// Mods are numbered. Those the player wants to keep on are not part of the problem.
pub struct Problem {
    pub count: usize,
    /// `deps[i]`: what `i` needs directly.
    pub deps: Vec<Vec<usize>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Switch on exactly these mods and see whether the problem is still there.
    Test { on: Set, suspects: usize },
    /// Each group causes the problem on its own; a group of several mods only does so together.
    Found(Vec<Set>),
    /// The problem stays with every mod off.
    NotMods,
}

/// The oracle has no answer yet for this set.
struct Ask {
    on: Set,
    suspects: usize,
}

const MAX_GROUPS: usize = 4;

impl Problem {
    /// The set plus everything it needs.
    pub fn closure(&self, set: &Set) -> Set {
        let mut out = set.clone();
        let mut todo: Vec<usize> = set.iter().copied().collect();
        while let Some(i) = todo.pop() {
            for d in &self.deps[i] {
                if out.insert(*d) {
                    todo.push(*d);
                }
            }
        }
        out
    }

    /// `from` without `gone` and without the mods that cannot work without `gone`.
    pub fn without(&self, from: &Set, gone: &Set) -> Set {
        from.iter().copied().filter(|i| self.closure(&Set::from([*i])).is_disjoint(gone)).collect()
    }

    /// Members of a group that nobody else in it needs: the culprits, not their libraries.
    pub fn tops(&self, group: &Set) -> Set {
        let tops: Set = group
            .iter()
            .copied()
            .filter(|i| !group.iter().any(|o| o != i && self.closure(&Set::from([*o])).contains(i)))
            .collect();
        // Mods that need each other in a circle have no top.
        if tops.is_empty() { group.clone() } else { tops }
    }

    pub fn next(&self, history: &[(Set, bool)]) -> Step {
        match self.solve(history) {
            Ok(s) => s,
            Err(a) => Step::Test { on: a.on, suspects: a.suspects },
        }
    }

    /// More mods never make a problem go away. That holds nearly always, and it saves many starts
    /// of the game.
    fn ask(&self, on: &Set, history: &[(Set, bool)], suspects: usize) -> Result<bool, Ask> {
        if let Some((_, bad)) = history.iter().rev().find(|(s, _)| s == on) {
            return Ok(*bad);
        }
        if on.len() == self.count || history.iter().any(|(s, bad)| *bad && s.is_subset(on)) {
            return Ok(true);
        }
        if history.iter().any(|(s, bad)| !*bad && on.is_subset(s)) {
            return Ok(false);
        }
        Err(Ask { on: on.clone(), suspects })
    }

    fn solve(&self, h: &[(Set, bool)]) -> Result<Step, Ask> {
        let mut remaining: Set = (0..self.count).collect();
        let mut groups = vec![];
        loop {
            let g = self.search(&remaining, h)?;
            remaining = self.without(&remaining, &self.tops(&g));
            groups.push(g);
            // Is the problem gone without them?
            if groups.len() == MAX_GROUPS || !self.ask(&remaining, h, 1)? {
                return Ok(Step::Found(groups));
            }
            // It is not: either there is another culprit, or mods have nothing to do with it.
            if self.ask(&Set::new(), h, 1)? {
                return Ok(Step::NotMods);
            }
        }
    }

    /// Smallest cause inside a set that is known to be bad.
    fn search(&self, within: &Set, h: &[(Set, bool)]) -> Result<Set, Ask> {
        // First assume a single culprit: plain halving, one test per step.
        let mut q = within.clone();
        while let Some(half) = self.half(&q) {
            let on = self.closure(&half);
            if self.ask(&on, h, q.len())? {
                q = q.intersection(&on).copied().collect();
            } else {
                q = q.difference(&on).copied().collect();
            }
        }
        let alone = self.closure(&q);
        if self.ask(&alone, h, q.len())? {
            return Ok(q);
        }
        // Good on its own, so it needs company. Start from the smallest set seen failing.
        let start = h.iter().filter(|(s, bad)| *bad && s.is_subset(within)).map(|(s, _)| s).min_by_key(|s| s.len()).unwrap_or(within);
        self.ddmin(start.clone(), h)
    }

    /// About half of the suspects, chosen so that it can run without the other half.
    fn half(&self, q: &Set) -> Option<Set> {
        let want = q.len() / 2;
        let mut cost: Vec<(usize, usize)> = q.iter().map(|i| (self.closure(&Set::from([*i])).intersection(q).count(), *i)).collect();
        // Large clusters first, so that they are not what makes the last addition overshoot.
        cost.sort_by_key(|(n, i)| (std::cmp::Reverse(*n), *i));
        let mut out = Set::new();
        for (_, i) in &cost {
            let mut more = out.clone();
            more.extend(self.closure(&Set::from([*i])).intersection(q));
            if more.len() <= want.max(1) {
                out = more;
            }
        }
        if out.is_empty() {
            // Every mod drags more than half along: take the lightest one if it leaves something.
            let (n, i) = cost.last()?;
            if *n < q.len() {
                out = self.closure(&Set::from([*i])).intersection(q).copied().collect();
            }
        }
        (!out.is_empty() && out.len() < q.len()).then_some(out)
    }

    /// Zeller's ddmin on sets that are closed under dependencies.
    fn ddmin(&self, mut t: Set, h: &[(Set, bool)]) -> Result<Set, Ask> {
        let mut n = 2;
        'outer: while t.len() > 1 {
            let items: Vec<usize> = t.iter().copied().collect();
            let parts: Vec<Set> = items.chunks(items.len().div_ceil(n)).map(|c| c.iter().copied().collect()).collect();
            for p in &parts {
                let on = self.closure(p);
                if on.len() < t.len() && self.ask(&on, h, t.len())? {
                    (t, n) = (on, 2);
                    continue 'outer;
                }
            }
            for p in &parts {
                let on = self.without(&t, p);
                if !on.is_empty() && on.len() < t.len() && self.ask(&on, h, t.len())? {
                    (t, n) = (on, 2.max(n - 1));
                    continue 'outer;
                }
            }
            if n >= t.len() {
                break;
            }
            n = (n * 2).min(t.len());
        }
        Ok(t)
    }
}

/// Tests still needed when one mod is to blame: the halving plus two checks.
pub fn expected(suspects: usize) -> u32 {
    if suspects <= 1 { 1 } else { usize::BITS - (suspects - 1).leading_zeros() + 2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Play the search against a simulated game.
    fn run(p: &Problem, bad: impl Fn(&Set) -> bool) -> (Step, usize) {
        let mut h = vec![];
        loop {
            match p.next(&h) {
                Step::Test { on, .. } => {
                    assert_eq!(on, p.closure(&on), "a mod was enabled without what it needs");
                    assert!(!h.iter().any(|(s, _)| *s == on), "asked twice");
                    let b = bad(&on);
                    h.push((on, b));
                    assert!(h.len() < 200, "does not end");
                }
                done => return (done, h.len()),
            }
        }
    }
    fn free(n: usize) -> Problem {
        Problem { count: n, deps: vec![vec![]; n] }
    }

    #[test]
    fn single_culprit_in_log_steps() {
        for n in [1, 2, 3, 7, 50, 200] {
            for bad in 0..n {
                let (s, steps) = run(&free(n), |on| on.contains(&bad));
                assert_eq!(s, Step::Found(vec![Set::from([bad])]), "{n} mods, {bad}");
                assert!(steps as u32 <= expected(n), "{n} mods took {steps}");
            }
        }
    }

    #[test]
    fn pairs_and_triples() {
        for n in [2, 9, 40] {
            for (a, b) in [(0, 1), (0, n - 1), (n / 2 - 1, n / 2), (n / 3, n - 1)] {
                if a == b {
                    continue;
                }
                let (s, steps) = run(&free(n), |on| on.contains(&a) && on.contains(&b));
                assert_eq!(s, Step::Found(vec![Set::from([a, b])]), "{n}: {a}+{b}");
                assert!(steps <= 45, "{n} mods took {steps}");
            }
        }
        let (s, _) = run(&free(24), |on| [3, 11, 19].iter().all(|x| on.contains(x)));
        assert_eq!(s, Step::Found(vec![Set::from([3, 11, 19])]));
    }

    #[test]
    fn independent_culprits_and_not_mods() {
        let (s, _) = run(&free(30), |on| on.contains(&4) || on.contains(&21));
        let Step::Found(mut g) = s else { panic!() };
        g.sort();
        assert_eq!(g, [Set::from([4]), Set::from([21])]);
        let (s, steps) = run(&free(30), |_| true);
        assert_eq!(s, Step::NotMods);
        assert!(steps <= 9, "{steps}");
    }

    #[test]
    fn libraries_follow_their_mods() {
        // 0 is a library of 1..=9, 10 needs 11, and 12..20 are free.
        let mut deps = vec![vec![]; 20];
        (1..10).for_each(|i| deps[i].push(0));
        deps[10].push(11);
        let p = Problem { count: 20, deps };
        for bad in 0..20 {
            let (s, _) = run(&p, |on| on.contains(&bad));
            assert_eq!(s, Step::Found(vec![Set::from([bad])]), "culprit {bad}");
        }
        let (s, _) = run(&p, |on| on.contains(&5) && on.contains(&10));
        let Step::Found(g) = s else { panic!() };
        assert_eq!(p.tops(&g[0]), Set::from([5, 10]));
    }

    #[test]
    fn circles_end() {
        let p = Problem { count: 6, deps: vec![vec![1], vec![2], vec![0], vec![], vec![], vec![]] };
        let (s, _) = run(&p, |on| on.contains(&1));
        assert_eq!(s, Step::Found(vec![Set::from([0, 1, 2])]));
        assert_eq!(expected(1), 1);
        assert_eq!(expected(64), 8);
    }
}
