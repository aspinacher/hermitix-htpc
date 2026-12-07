#![cfg(test)]

mod common;

#[path = "tests/apply.rs"]
mod apply;
#[path = "tests/outbox.rs"]
mod outbox;
#[path = "tests/push.rs"]
mod push;
#[path = "tests/wire.rs"]
mod wire;
