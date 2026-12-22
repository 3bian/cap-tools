// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::value::{NONE, Shape, Stop, Store};

pub fn merge(store: &mut Store, base: u32, over: u32) -> Result<u32, Stop> {
    let mut result = store.duplicate(base)?;
    let remove = store.lookup(over, b":remove");
    if remove != NONE && store.shape(remove) == Shape::Vector {
        let mut e = store.first(remove);
        while e != NONE {
            let mut key = [0u8; 64];
            let n = cap_common::text::words::copy(&mut key, store.text(e));
            result = without(store, result, &key[..n])?;
            e = store.next(e);
        }
    }
    let mut k = store.first(over);
    while k != NONE {
        let v = store.next(k);
        if v == NONE {
            break;
        }
        if store.is(k, b":remove") {
            k = store.next(v);
            continue;
        }
        let existing = store.lookup(result, store.text(k));
        let value = if existing != NONE
            && store.shape(existing) == Shape::Map
            && store.shape(v) == Shape::Map
        {
            merge(store, existing, v)?
        } else {
            store.duplicate(v)?
        };
        let key = store.duplicate(k)?;
        store.put(result, key, value);
        k = store.next(v);
    }
    Ok(result)
}

pub fn without(store: &mut Store, map: u32, key: &[u8]) -> Result<u32, Stop> {
    let result = store.sequence(Shape::Map, store.origin(map))?;
    let mut k = store.first(map);
    while k != NONE {
        let v = store.next(k);
        if v == NONE {
            break;
        }
        if !store.is(k, key) {
            let kd = store.duplicate(k)?;
            let vd = store.duplicate(v)?;
            store.push(result, kd);
            store.push(result, vd);
        }
        k = store.next(v);
    }
    Ok(result)
}

pub fn set_body(store: &mut Store, form: u32, body: u32) {
    let name = store.child(form, 1);
    store.splice_after(name, body);
    store.relink(form);
}
