package com.bb_docs.hermitix.taxonomy.mapper;

import com.bb_docs.hermitix.taxonomy.model.TaxDimension;
import com.bb_docs.hermitix.taxonomy.model.TaxNode;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface TaxMapper {

    int insertDimension(TaxDimension dimension);

    int updateDimension(@Param("id") String id, @Param("name") String name);

    int deleteDimension(@Param("id") String id);

    List<TaxDimension> listDimensions(@Param("domain") String domain, @Param("userId") String userId);

    TaxDimension findDimension(@Param("id") String id);

    int insertNode(TaxNode node);

    int updateNode(@Param("id") String id, @Param("name") String name);

    int deleteNode(@Param("id") String id);

    int deleteNodesByDimension(@Param("dimensionId") String dimensionId);

    List<TaxNode> listNodes(@Param("dimensionId") String dimensionId);

    TaxNode findNode(@Param("id") String id);

    int countChildren(@Param("dimensionId") String dimensionId, @Param("parentId") String parentId);

    int insertLink(@Param("id") String id, @Param("domain") String domain,
                   @Param("itemId") String itemId, @Param("nodeId") String nodeId);

    int deleteLink(@Param("itemId") String itemId, @Param("nodeId") String nodeId);

    int deleteLinksByDimension(@Param("dimensionId") String dimensionId);

    int deleteLinksByNode(@Param("nodeId") String nodeId);

    List<String> itemIdsByNode(@Param("nodeId") String nodeId);

    List<String> nodeIdsByItem(@Param("domain") String domain, @Param("itemId") String itemId);
}
