package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.PackageReleaseRow;
import com.bb_docs.hermitix.lobby.model.PackageRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** packages / package_releases mapper（第二批包目录端点用；V1 先建表+基础读写）。 */
public interface PackageMapper {

    int insertPackage(PackageRow row);

    List<PackageRow> selectPackages();

    int insertRelease(PackageReleaseRow row);

    List<PackageReleaseRow> selectReleases(@Param("os") String os, @Param("arch") String arch, @Param("channel") String channel);
}
