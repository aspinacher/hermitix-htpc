package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.PackageMapper;
import com.bb_docs.hermitix.lobby.model.PackageReleaseRow;
import com.bb_docs.hermitix.lobby.model.PackageRow;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.Instant;
import java.util.List;
import java.util.UUID;

/** 包与发布管理（packages / package_releases）：桌面端安装包目录。 */
public final class LobbyPackageService {

    private final DataAccess data;

    public LobbyPackageService(DataAccess data) {
        this.data = data;
    }

    public List<PackageRow> packages() {
        return data.mapper(PackageMapper.class).selectPackages();
    }

    public List<PackageReleaseRow> releases(String os, String arch, String channel) {
        return data.mapper(PackageMapper.class).selectReleases(os, arch, channel);
    }

    public PackageRow createPackage(String name, String kind, String license, String publisher, String homepage) {
        PackageRow row = new PackageRow(UUID.randomUUID().toString(), name, kind, license, publisher, homepage, Instant.now());
        data.mapper(PackageMapper.class).insertPackage(row);
        return row;
    }

    public PackageReleaseRow createRelease(String packageId, String version, String channel, String os, String arch,
            String format, String sha256, long size, String url, String minAppVersion) {
        PackageReleaseRow row = new PackageReleaseRow(UUID.randomUUID().toString(), packageId, version, channel, os, arch,
                format, sha256, size, url, minAppVersion, Instant.now());
        data.mapper(PackageMapper.class).insertRelease(row);
        return row;
    }
}
