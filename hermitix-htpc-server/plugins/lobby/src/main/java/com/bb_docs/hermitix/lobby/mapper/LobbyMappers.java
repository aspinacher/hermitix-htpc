package com.bb_docs.hermitix.lobby.mapper;

import java.util.List;

/** 本插件全部 mapper 清单：registerMappers + assertMappersRegistered（FP-C34 / media M-2 教训前置）。 */
public final class LobbyMappers {

    private LobbyMappers() {
    }

    public static List<Class<?>> all() {
        return List.of(
                GameMapper.class,
                FavoriteMapper.class,
                TagMapper.class,
                GameTagMapper.class,
                EmulatorProfileMapper.class,
                EmulatorTemplateMapper.class,
                SettingsMapper.class,
                SyncJournalMapper.class,
                MetadataCacheMapper.class,
                PackageMapper.class,
                AuthUserMapper.class,
                UserGameStateMapper.class,
                DeviceMapper.class,
                RoomMapper.class);
    }
}
