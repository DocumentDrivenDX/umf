from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pyspark.sql.types import DataType

VALID_PYSPARK_TYPES = frozenset(
    {
        "StringType",
        "IntegerType",
        "LongType",
        "ShortType",
        "ByteType",
        "DecimalType",
        "FloatType",
        "DoubleType",
        "BooleanType",
        "DateType",
        "TimestampType",
    }
)

NUMERIC_TYPE_NAMES = frozenset(
    {
        "IntegerType",
        "LongType",
        "ShortType",
        "ByteType",
        "DecimalType",
        "FloatType",
        "DoubleType",
        "INTEGER",
        "INT",
        "BIGINT",
        "SMALLINT",
        "TINYINT",
        "DECIMAL",
        "NUMERIC",
        "FLOAT",
        "DOUBLE",
        "REAL",
    }
)


def is_numeric_data_type(data_type: str | None) -> bool:
    if not data_type:
        return False
    base = data_type.split("(")[0].strip().rstrip("()")
    return base in NUMERIC_TYPE_NAMES or base.upper() in NUMERIC_TYPE_NAMES


def map_pyspark_to_sql_type(data_type: str) -> str:
    pyspark_to_sql = {
        "StringType": "STRING",
        "IntegerType": "INTEGER",
        "LongType": "BIGINT",
        "ShortType": "SMALLINT",
        "ByteType": "TINYINT",
        "DecimalType": "DECIMAL",
        "FloatType": "FLOAT",
        "DoubleType": "DOUBLE",
        "BooleanType": "BOOLEAN",
        "DateType": "DATE",
        "TimestampType": "TIMESTAMP",
    }

    base_type = data_type.rstrip("()")

    if base_type.upper().startswith("EMBEDDING"):
        return "ARRAY<FLOAT>"

    if base_type in pyspark_to_sql:
        return pyspark_to_sql[base_type]

    if data_type.isupper():
        return data_type

    return "STRING"


def map_to_gx_spark_type(data_type: str) -> str:
    # SQL-style UMF type mapping (preserves DATE -> StringType per ADR-001)
    if data_type.upper().startswith("EMBEDDING"):
        return "ArrayType"

    mapping = {
        "VARCHAR": "StringType",
        "STRING": "StringType",
        "INTEGER": "IntegerType",
        "INT": "IntegerType",
        "BIGINT": "LongType",
        "SMALLINT": "ShortType",
        "TINYINT": "ByteType",
        "DECIMAL": "DecimalType",
        "FLOAT": "FloatType",
        "DOUBLE": "DoubleType",
        "BOOLEAN": "BooleanType",
        "DATE": "StringType",  # Dates stored as YYYYMMDD strings (ADR-001)
        "DATETIME": "TimestampType",
        "TIMESTAMP": "TimestampType",
    }

    if data_type in VALID_PYSPARK_TYPES:
        return data_type

    base_type = data_type.rstrip("()")
    if base_type in VALID_PYSPARK_TYPES:
        return base_type

    return mapping.get(data_type.upper(), "StringType")


def map_to_pyspark_type(data_type: str) -> str:
    # SQL-style UMF type mapping (preserves DATE -> StringType per ADR-001)
    if data_type.upper().startswith("EMBEDDING"):
        return "ArrayType(FloatType())"

    mapping = {
        "VARCHAR": "StringType()",
        "STRING": "StringType()",
        "INTEGER": "IntegerType()",
        "INT": "IntegerType()",
        "BIGINT": "LongType()",
        "SMALLINT": "ShortType()",
        "TINYINT": "ByteType()",
        "DECIMAL": "DecimalType()",
        "FLOAT": "FloatType()",
        "DOUBLE": "DoubleType()",
        "BOOLEAN": "BooleanType()",
        "DATE": "StringType()",  # Dates stored as YYYYMMDD strings (ADR-001)
        "DATETIME": "TimestampType()",
        "TIMESTAMP": "TimestampType()",
    }

    if data_type in VALID_PYSPARK_TYPES:
        return f"{data_type}()"

    base_type = data_type.rstrip("()")
    if base_type in VALID_PYSPARK_TYPES:
        return f"{base_type}()"

    return mapping.get(data_type.upper(), "StringType()")


def map_to_json_type(data_type: str) -> str:
    if data_type.upper().startswith("EMBEDDING"):
        return "array"

    mapping = {
        "VARCHAR": "string",
        "STRING": "string",
        "INTEGER": "integer",
        "INT": "integer",
        "BIGINT": "integer",
        "DECIMAL": "number",
        "FLOAT": "number",
        "DOUBLE": "number",
        "BOOLEAN": "boolean",
        "DATE": "string",
        "DATETIME": "string",
        "TIMESTAMP": "string",
    }
    return mapping.get(data_type.upper(), "string")


def map_to_pyspark_type_obj(data_type: str) -> "DataType":
    if data_type.upper().startswith("EMBEDDING"):
        from pyspark.sql.types import ArrayType, FloatType

        return ArrayType(FloatType())

    from pyspark.sql.types import (
        BooleanType,
        ByteType,
        DateType,
        DecimalType,
        DoubleType,
        FloatType,
        IntegerType,
        LongType,
        ShortType,
        StringType,
        TimestampType,
    )

    base_type = data_type.rstrip("()").upper()

    type_map: dict[str, DataType] = {
        "STRING": StringType(),
        "STRINGTYPE": StringType(),
        "VARCHAR": StringType(),
        "INTEGER": IntegerType(),
        "INTEGERTYPE": IntegerType(),
        "INT": IntegerType(),
        "LONG": LongType(),
        "LONGTYPE": LongType(),
        "BIGINT": LongType(),
        "SHORT": ShortType(),
        "SHORTTYPE": ShortType(),
        "SMALLINT": ShortType(),
        "BYTE": ByteType(),
        "BYTETYPE": ByteType(),
        "TINYINT": ByteType(),
        "DECIMAL": DecimalType(),
        "DECIMALTYPE": DecimalType(),
        "FLOAT": FloatType(),
        "FLOATTYPE": FloatType(),
        "DOUBLE": DoubleType(),
        "DOUBLETYPE": DoubleType(),
        "BOOLEAN": BooleanType(),
        "BOOLEANTYPE": BooleanType(),
        "DATE": DateType(),
        "DATETYPE": DateType(),
        "DATETIME": TimestampType(),
        "TIMESTAMP": TimestampType(),
        "TIMESTAMPTYPE": TimestampType(),
    }

    return type_map.get(base_type, StringType())
