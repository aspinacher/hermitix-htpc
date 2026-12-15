package com.bb_docs.hermitix.lobby.model;

/** game_tags ⨝ tags 的展示视图（列表富化用：[{id,name}]）。 */
public record GameTagView(
        String gameId,
        String tagId,
        String name) {
}
