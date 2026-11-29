//! music.playlists：歌单+运行时队列业务模块（MUS-03/25，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=契约盘点.md + 01 卷 §4.4/SC-09）：
//! - 持久歌单：GET/POST /api/music/playlists（POST 回 200 Playlist 实体非 201，入参 {name}）、
//!   DELETE /api/music/playlists/{id}（204 无体，服务端级联删曲目、无属主校验 D-MUS-02 照发）；
//! - 歌单曲目：POST /api/music/playlists/{id}/tracks（ack {playlistId,trackId,position}，
//!   position=max+1 从 1、**同一 trackId 可重复入队** D-MUS-03）、
//!   DELETE …/tracks/{trackId}（204 无体，一次删全部同曲目行）；
//! - 运行时队列：MUS-25（Should）本地快照持久化（music_play_queues，items_json 有序数组+
//!   上下文、current_index；纯本地不同步）——与歌单边界=运行时 vs 持久（MED-26 不合并口径）；
//! - 读取端点 planned 前（服务端无 playlist 内容读取端点）=本地累积态为展示源；
//! - 写侧 outbox 同事务红线（§1.5）：歌单/favorite 变更=本地缓存 upsert+sync_outbox enqueue
//!   同一 &mut tx，实体仅 music_playlist/music_favorite（ADR 前仅此两实体）；
//!   MUS-24 家庭共建=shared 列 LWW（updated_at 主比较键），客户端不做越权兜底。
//! 范本：hermitix-media src/library.rs 写侧（M3-b 续派）、hermitix-learn src/decks.rs（M5-c）。
