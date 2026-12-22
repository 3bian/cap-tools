// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const COMPARED: usize = 31;

pub fn distance(a: &[u8], b: &[u8]) -> usize {
    let mut row = [0usize; COMPARED + 1];
    let la = if a.len() > COMPARED {
        COMPARED
    } else {
        a.len()
    };
    let lb = if b.len() > COMPARED {
        COMPARED
    } else {
        b.len()
    };
    let mut j = 0;
    while j <= lb {
        row[j] = j;
        j += 1;
    }
    let mut i = 1;
    while i <= la {
        let mut diagonal = row[0];
        row[0] = i;
        let mut j = 1;
        while j <= lb {
            let above = row[j];
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut best = diagonal + cost;
            if above + 1 < best {
                best = above + 1;
            }
            if row[j - 1] + 1 < best {
                best = row[j - 1] + 1;
            }
            row[j] = best;
            diagonal = above;
            j += 1;
        }
        i += 1;
    }
    row[lb]
}

pub fn nearest(word: &[u8], candidates: &[&[u8]]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_distance = usize::MAX;
    let mut index = 0;
    while index < candidates.len() {
        let candidate = candidates[index];
        let edits = distance(word, candidate);
        let longer = if word.len() > candidate.len() {
            word.len()
        } else {
            candidate.len()
        };
        if edits * 3 <= longer && edits < best_distance {
            best = Some(index);
            best_distance = edits;
        }
        index += 1;
    }
    best
}
