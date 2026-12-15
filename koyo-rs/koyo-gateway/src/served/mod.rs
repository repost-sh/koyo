//! The gateway's own services: `koyo.pool.v1.PoolService` on its front door, made for the peer
//! each connection's handshake proved (`pool`), its exchange of the pool both ways (`exchange`)
//! and joining with a code (`join`); and `koyo.gateway.v1.GatewayService` on its socket, for this
//! user's processes (`local`), which write the pool's records through it (`records`). A call's
//! work that saves, which locks and flushes the disk, runs where it may block.

pub mod exchange;
pub mod join;
pub mod local;
pub mod pool;
pub mod records;
