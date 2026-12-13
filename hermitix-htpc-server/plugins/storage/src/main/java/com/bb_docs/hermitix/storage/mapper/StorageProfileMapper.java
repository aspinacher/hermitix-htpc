package com.bb_docs.hermitix.storage.mapper;

import com.bb_docs.hermitix.storage.StorageProfile;
import org.apache.ibatis.annotations.Param;

import java.util.List;
import java.util.Optional;

public interface StorageProfileMapper {

    int insert(StorageProfile p);

    int update(StorageProfile p);

    Optional<StorageProfile> findById(String id);

    List<StorageProfile> findAll();

    List<StorageProfile> findByScopes(@Param("scopes") List<String> scopes);

    int deleteById(String id);
}
