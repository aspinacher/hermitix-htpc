package com.bb_docs.hermitix.book.model;

/** V2 书籍-分类关联（第 187 轮）；一书可挂多个分类。 */
public class BookCategoryLink {

    private String id;
    private String bookId;
    private String categoryId;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getBookId() { return bookId; }
    public void setBookId(String bookId) { this.bookId = bookId; }
    public String getCategoryId() { return categoryId; }
    public void setCategoryId(String categoryId) { this.categoryId = categoryId; }
}
