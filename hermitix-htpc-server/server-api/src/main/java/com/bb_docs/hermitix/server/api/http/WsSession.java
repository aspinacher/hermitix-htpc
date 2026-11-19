package com.bb_docs.hermitix.server.api.http;

/** WS 会话抽象：send=文本帧广播给本连接；sessionId 宿主分配。 */
public interface WsSession {

    String sessionId();

    /** 握手时携带的鉴权 token（query ?token=），供插件做 WS 鉴权（L-11）。 */
    String authToken();

    String userId();

    /** 插件鉴权通过后回填用户 id（用于定向广播）。 */
    void setUserId(String userId);

    void send(String text);

    void close();
}
