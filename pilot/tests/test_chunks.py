from specnative_pilot.chunks import DOCUMENT, HEADING_LEVEL, MAX_CHARS, PARAGRAPH, content_hash, split_document

DOC = """# SPEC.md

```toml
id = "SPEC-9"

state = "active"
```

## Resumen

Buscar por significado.

## Requisitos

### RF-1

Primer párrafo.

Segundo párrafo.
"""


def by_level(chunks, level):
    return [chunk for chunk in chunks if chunk.level == level]


def test_every_document_has_one_document_chunk_first_and_it_has_no_parent():
    chunks = split_document(DOC, "fallback")
    assert chunks[0].level == DOCUMENT and chunks[0].parent is None and chunks[0].position == 0
    assert len(by_level(chunks, DOCUMENT)) == 1


def test_titles_hang_from_the_document_and_paragraphs_from_their_title():
    chunks = split_document(DOC, "fallback")
    for title in by_level(chunks, HEADING_LEVEL):
        assert title.parent == 0
    for paragraph in by_level(chunks, PARAGRAPH):
        assert chunks[paragraph.parent].level == HEADING_LEVEL
        assert chunks[paragraph.parent].heading == paragraph.heading
    assert [c.position for c in chunks] == list(range(len(chunks)))


def test_headings_carry_their_ancestors():
    headings = {chunk.heading for chunk in split_document(DOC, "x")}
    assert "SPEC.md > Requisitos > RF-1" in headings


def test_each_paragraph_is_its_own_chunk():
    texts = [chunk.text for chunk in by_level(split_document(DOC, "x"), PARAGRAPH) if chunk.heading.endswith("RF-1")]
    assert texts == ["Primer párrafo.", "Segundo párrafo."]


def test_the_title_chunk_keeps_the_text_directly_under_it():
    chunks = split_document(DOC, "x")
    rf1 = next(c for c in by_level(chunks, HEADING_LEVEL) if c.heading.endswith("RF-1"))
    assert rf1.text == "Primer párrafo.\n\nSegundo párrafo."


def test_the_document_chunk_has_title_outline_and_opening_prose_but_not_metadata():
    document = split_document(DOC, "x")[0]
    assert document.heading == "SPEC.md"
    assert "SPEC.md > Requisitos > RF-1" in document.text
    assert "Buscar por significado." in document.text
    assert "SPEC-9" not in document.text


def test_a_document_without_a_level_one_title_uses_the_fallback():
    assert split_document("## Solo\n\nTexto.\n", "SPEC-demo")[0].heading == "SPEC-demo"


def test_a_fenced_block_is_not_split_and_its_hashes_are_not_titles():
    text = "# T\n\n## A\n\n```text\n# no es título\n\nni se corta\n```\n"
    chunks = split_document(text, "x")
    assert not any("no es título" in chunk.heading for chunk in chunks)
    block = by_level(chunks, PARAGRAPH)[0]
    assert "# no es título" in block.text and "ni se corta" in block.text


def test_an_oversized_paragraph_is_cut_to_fit_and_loses_no_text():
    line = "palabra " * 10
    big = "\n".join(line for _ in range(100))
    chunks = split_document(f"# T\n\n## A\n\n{big}\n", "x", max_chars=300)
    pieces = [chunk.text for chunk in by_level(chunks, PARAGRAPH)]
    assert len(pieces) > 1 and all(len(piece) <= 300 for piece in pieces)
    assert "".join(piece.replace("\n", "") for piece in pieces).replace(" ", "") == big.replace("\n", "").replace(" ", "")
    assert all(len(chunk.text) <= 300 for chunk in chunks)


def test_a_single_line_longer_than_the_limit_is_still_cut():
    pieces = by_level(split_document("# T\n\n## A\n\n" + "x" * 1000 + "\n", "x", max_chars=400), PARAGRAPH)
    assert [len(piece.text) for piece in pieces] == [400, 400, 200]


def test_a_title_with_one_paragraph_shares_its_hash_so_it_is_embedded_once():
    chunks = split_document("# T\n\n## Resumen\n\nUn solo párrafo.\n", "x")
    title = next(c for c in by_level(chunks, HEADING_LEVEL) if c.heading.endswith("Resumen"))
    paragraph = next(c for c in by_level(chunks, PARAGRAPH) if c.heading.endswith("Resumen"))
    assert title.text_hash == paragraph.text_hash


def test_the_same_text_under_another_title_has_another_hash():
    assert content_hash("A", "texto") != content_hash("B", "texto")
    assert content_hash("A", "texto") == content_hash("A", "texto")


def test_default_limit_is_what_the_contract_says():
    assert MAX_CHARS == 1500


def test_an_empty_document_still_yields_its_document_chunk():
    chunks = split_document("", "vacío")
    assert [chunk.level for chunk in chunks] == [DOCUMENT] and chunks[0].heading == "vacío"
