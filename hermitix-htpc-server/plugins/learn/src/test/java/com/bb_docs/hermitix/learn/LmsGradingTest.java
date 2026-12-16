package com.bb_docs.hermitix.learn;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B3 客观题比对单测（LmsGrading.objectiveMatches 纯函数）：fill_blank 归一化回归——
 * fill_blank 必须与 single_choice/true_false 同口径经 scalarText 归一后再比对，
 * 不得裸比对 JSON 字符串（JSON 包装形态静默失配判 0 分缺陷的回归防线）。 */
class LmsGradingTest {

    @Test
    @DisplayName("fill_blank：JSON 包装答案 vs 裸文本作答 → 匹配（修复回归：修复前裸比对判 0 分）")
    void fillBlankJsonWrappedAnswerAgainstBareResponse() {
        assertTrue(LmsGrading.objectiveMatches("fill_blank", "需求", "{\"answer\":\"需求\"}"));
    }

    @Test
    @DisplayName("fill_blank：两侧均 JSON 包装（字段名不同）→ 匹配")
    void fillBlankBothSidesJsonWrapped() {
        assertTrue(LmsGrading.objectiveMatches("fill_blank", "{\"response\":\"需求\"}", "{\"answer\":\"需求\"}"));
    }

    @Test
    @DisplayName("fill_blank：裸文本 vs 裸文本 → 匹配（回归：裸文本语义不受修复影响）")
    void fillBlankBareTextStillMatches() {
        assertTrue(LmsGrading.objectiveMatches("fill_blank", "需求", "需求"));
    }

    @Test
    @DisplayName("fill_blank：错误答案仍 0 分")
    void fillBlankWrongAnswerDoesNotMatch() {
        assertFalse(LmsGrading.objectiveMatches("fill_blank", "供给", "需求"));
    }

    @Test
    @DisplayName("fill_blank：忽略大小写语义保留")
    void fillBlankIgnoresCase() {
        assertTrue(LmsGrading.objectiveMatches("fill_blank", "abc", "ABC"));
    }
}
