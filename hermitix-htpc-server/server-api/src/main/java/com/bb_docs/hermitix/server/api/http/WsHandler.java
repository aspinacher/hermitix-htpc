package com.bb_docs.hermitix.server.api.http;

/** WebSocket 会话处理（握手鉴权由宿主 authFilter 完成，与 HTTP 一致）。 */
public interface WsHandler {

    void onOpen(WsSession session);

    void onMessage(WsSession session, String text);

    void onClose(WsSession session);
}
