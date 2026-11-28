//! client（M3-b 施工中：media-client-worker）：media AuthAdapter（Raw 信封）+ pair/login
//! + mDNS 薄化。范本=lobby client/mod.rs（new→normalize_base_url/ApiClient+TokenStore+
//! DomainLimiter/seat_token/net_to_hermit/opts 助手）；media 路径与 /api/discover 走 Raw 平铺
//! （net::envelope_for_path）；分页 page+size，history/playback 走 limit 制（D-MEDIA-04）。
