package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.PackageMapper;
import com.bb_docs.hermitix.lobby.model.PackageReleaseRow;
import com.bb_docs.hermitix.lobby.model.PackageRow;
import com.bb_docs.hermitix.lobby.model.TemplateReleaseRow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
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

    /**
     * 空壳修复（契约八节）：真删 package 行 + 级联 releases（FK 约束要求先删子行）。
     * package 不存在 → 404。
     */
    public void deletePackage(String packageId) {
        PackageMapper mapper = data.mapper(PackageMapper.class);
        if (mapper.selectPackageById(packageId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "安装包不存在: " + packageId);
        }
        mapper.deleteReleasesByPackage(packageId);
        mapper.deletePackage(packageId);
    }

    /**
     * 空壳修复（契约八节）：真更新 release 的 url/sha256/size/format（body 字段；null 不改）。
     * release 不存在 → 404；全空字段 → 400。
     */
    public PackageReleaseRow updateReleaseArtifact(String releaseId, String url, String sha256, Long size, String format) {
        PackageMapper mapper = data.mapper(PackageMapper.class);
        PackageReleaseRow existing = mapper.selectReleaseById(releaseId);
        if (existing == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "发布不存在: " + releaseId);
        }
        if (url == null && sha256 == null && size == null && format == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "url/sha256/size/format 至少提供一项");
        }
        mapper.updateReleaseArtifact(releaseId, url, sha256, size, format);
        return mapper.selectReleaseById(releaseId);
    }

    /** A11：模板绑定 package 的 release 数（0=无对应平台版本，推荐依据）。 */
    public long releaseCountByTemplate(String templateId) {
        return data.mapper(PackageMapper.class).countReleasesByTemplate(templateId);
    }

    /** A8：模板绑定 package 的全部 release（含包名）。 */
    public List<TemplateReleaseRow> releasesByTemplate(String templateId) {
        return data.mapper(PackageMapper.class).selectReleasesByTemplate(templateId);
    }

    /** A8 管理侧：模板↔安装包绑定/改绑；package 不存在 → 404。 */
    public void bindTemplate(String packageId, String templateId) {
        PackageMapper mapper = data.mapper(PackageMapper.class);
        if (mapper.selectPackageById(packageId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "安装包不存在: " + packageId);
        }
        mapper.bindTemplate(packageId, templateId);
    }
}
