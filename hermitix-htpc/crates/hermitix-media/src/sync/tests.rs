#![cfg(test)]

mod common;

#[path = "tests/apply.rs"]
mod apply;
#[path = "tests/e2e.rs"]
mod e2e;
#[path = "tests/outbox.rs"]
mod outbox;
#[path = "tests/wire.rs"]
mod wire;
