package com.bb_docs.hermitix.lobby.service;

import java.util.Map;

/** Steam 详情拉取抽象（生产=SteamProxyService；单测=桩）。LobbyGameLibraryService 只依赖本接口。 */
public interface SteamAppDetailsProvider {

    /** 按 appid 拉详情；键：appId/name/shortDescription/headerImage/releaseDate/developers/publishers。 */
    Map<String, Object> appDetails(String appId);
}
