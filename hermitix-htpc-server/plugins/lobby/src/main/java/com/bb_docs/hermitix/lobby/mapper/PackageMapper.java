package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.PackageReleaseRow;
import com.bb_docs.hermitix.lobby.model.TemplateReleaseRow;
import com.bb_docs.hermitix.lobby.model.PackageRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** packages / package_releases mapper（第二批包目录端点用；V1 先建表+基础读写）。 */
public interface PackageMapper {

    int insertPackage(PackageRow row);

    List<PackageRow> selectPackages();

    int insertRelease(PackageReleaseRow row);

    List<PackageReleaseRow> selectReleases(@Param("os") String os, @Param("arch") String arch, @Param("channel") String channel);

    PackageReleaseRow selectReleaseById(@Param("id") String id);

    PackageRow selectPackageById(@Param("id") String id);

    int deletePackage(@Param("id") String id);

    /** 级联删除某 package 的全部 release（空壳修复 adminDeletePackage 前置步骤，FK 约束）。 */
    int deleteReleasesByPackage(@Param("packageId") String packageId);

    /** release 的 url/sha256/size/format 更新（null 字段不改；空壳修复 adminUpdateArtifact）。 */
    int updateReleaseArtifact(@Param("id") String id, @Param("url") String url,
                              @Param("sha256") String sha256, @Param("size") Long size,
                              @Param("format") String format);

    /** 模板绑定的 package 的 release 数（A11 推荐依据）。 */
    long countReleasesByTemplate(@Param("templateId") String templateId);

    /** A8：模板绑定 package 的全部 release（含包名）。 */
    List<TemplateReleaseRow> selectReleasesByTemplate(@Param("templateId") String templateId);

    /** 模板↔安装包绑定/改绑（A8 管理侧）。 */
    int bindTemplate(@Param("packageId") String packageId, @Param("templateId") String templateId);
}
