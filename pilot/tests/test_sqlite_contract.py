import re
from pathlib import Path

import pytest

from specnative_pilot.database import describe_schema, migration_files, schema_directory

CONTRACT = Path(__file__).parents[2] / "docs" / "sqlite-contract.md"
DATABASES = ("memory", "index")


def published(name):
    text = CONTRACT.read_text(encoding="utf-8")
    match = re.search(rf"<!-- schema:{name}:begin -->\n```text\n(.*?)\n```\n<!-- schema:{name}:end -->", text, re.S)
    assert match, f"docs/sqlite-contract.md no tiene el bloque schema:{name}"
    return match.group(1)


@pytest.mark.parametrize("name", DATABASES)
def test_published_schema_matches_the_sql_files(name):
    assert published(name) == describe_schema(schema_directory(name)), (
        "El contrato y los .sql divergen. Regenera el bloque con describe_schema() "
        f"y actualiza docs/sqlite-contract.md ({name})."
    )


def test_every_packaged_database_is_in_the_contract():
    packaged = {path.name for path in schema_directory("memory").parent.iterdir() if path.is_dir()}
    assert packaged == set(DATABASES)


def test_contract_names_the_current_file_locations():
    text = CONTRACT.read_text(encoding="utf-8")
    for name in DATABASES:
        assert f".specnative/agent/{name}.sqlite3" in text


def test_the_migration_name_rule_in_the_contract_is_the_one_in_force():
    from specnative_pilot.database import MIGRATION_NAME

    # The code captures the number with a group; the document does not need to show it.
    without_group = MIGRATION_NAME.pattern.replace("(", "", 1).replace(")", "", 1)
    assert without_group in CONTRACT.read_text(encoding="utf-8")


def test_both_databases_start_at_version_one():
    for name in DATABASES:
        assert [number for number, _ in migration_files(schema_directory(name))] == [1]
