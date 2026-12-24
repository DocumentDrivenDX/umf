"""Domain type registry and inference for UMF columns."""

import logging
from dataclasses import dataclass
from pathlib import Path
import re
from typing import Any

import yaml


COMMON_ABBREVIATIONS: dict[str, list[str]] = {
    "mbr": ["member"],
    "dt": ["date"],
    "cd": ["code"],
    "desc": ["description"],
    "amt": ["amount"],
    "qty": ["quantity"],
    "num": ["number"],
    "addr": ["address"],
    "prov": ["provider"],
    "clm": ["claim"],
    "svc": ["service"],
    "diag": ["diagnosis"],
    "proc": ["procedure"],
    "id": ["identifier", "id"],
    "nm": ["name"],
    "tp": ["type"],
    "st": ["state", "status"],
    "ct": ["count"],
}


def expand_column_name(name: str) -> list[str]:
    parts = name.lower().split("_")
    options_per_part: list[list[str]] = []
    for part in parts:
        if part in COMMON_ABBREVIATIONS:
            options_per_part.append([part, *COMMON_ABBREVIATIONS[part]])
        else:
            options_per_part.append([part])

    candidates = [name.lower()]
    combos: list[list[str]] = [[]]
    for options in options_per_part:
        combos = [existing + [opt] for existing in combos for opt in options]
    for combo in combos:
        candidates.append("_".join(combo))

    return list(dict.fromkeys(candidates))


@dataclass
class InferenceResult:
    domain_type: str | None
    confidence: float
    explanation: str
    runner_up: str | None = None
    runner_up_confidence: float = 0.0


class DomainTypeRegistry:
    def __init__(
        self,
        registry_path: str | Path | None = None,
        *,
        registry_data: dict[str, Any] | None = None,
    ) -> None:
        self.logger = logging.getLogger(self.__class__.__name__)
        self.domain_types: dict[str, dict[str, Any]] = {}

        if registry_data is not None:
            self.registry_path = None
            self.domain_types = registry_data.get("domain_types", {})
            self._validate_regex_patterns()
        else:
            self.registry_path = registry_path or self._get_default_registry_path()
            self._load_registry()

    @staticmethod
    def _get_default_registry_path() -> Path:
        return Path(__file__).parent.parent / "domain_types.yaml"

    def _load_registry(self) -> None:
        registry_file = Path(self.registry_path)
        if not registry_file.exists():
            msg = f"Domain type registry not found: {registry_file}"
            raise FileNotFoundError(msg)

        try:
            with registry_file.open() as f:
                data = yaml.safe_load(f)
                self.domain_types = data.get("domain_types", {})
                self.logger.debug(
                    f"Loaded {len(self.domain_types)} domain types from {registry_file}"
                )
        except yaml.YAMLError as e:
            msg = f"Failed to parse domain type registry: {e}"
            raise ValueError(msg) from e

        self._validate_regex_patterns()

    def _validate_regex_patterns(self) -> None:
        for type_name, type_def in self.domain_types.items():
            detection = type_def.get("detection", {})
            pattern = detection.get("sample_value_pattern")
            if pattern:
                try:
                    re.compile(pattern)
                except re.error as e:
                    msg = f"Invalid regex in domain type '{type_name}' sample_value_pattern: {e}"
                    raise ValueError(msg) from e

    def get_domain_type(self, name: str) -> dict[str, Any] | None:
        return self.domain_types.get(name)

    def list_domain_types(self) -> list[str]:
        return list(self.domain_types.keys())

    def get_validation_specs(self, domain_type: str) -> list[dict[str, Any]]:
        dt = self.get_domain_type(domain_type)
        if not dt:
            return []

        if "validations" in dt:
            return dt["validations"]
        if "validation" in dt:
            return [dt["validation"]]
        return []

    def get_sample_generator_method(self, domain_type: str) -> str | None:
        dt = self.get_domain_type(domain_type)
        if dt and "sample_generation" in dt:
            return dt["sample_generation"].get("method")
        return None

    def get_expected_base_type(self, domain_type: str) -> str | None:
        validations = self.get_validation_specs(domain_type)
        for validation in validations:
            if validation.get("type") == "expect_column_values_to_be_of_type":
                type_value = validation.get("kwargs", {}).get("type_")
                if type_value:
                    if type_value.startswith("__") and type_value.endswith("__"):
                        return None
                    return type_value.upper().replace("TYPE", "")
        return None

    def is_domain_type_compatible_with_data_type(
        self, domain_type: str, data_type: str
    ) -> bool:
        expected = self.get_expected_base_type(domain_type)
        if expected is None:
            return True

        data_type_upper = data_type.upper().replace("TYPE", "")

        if expected == "DATE":
            return data_type_upper in ("DATE", "TIMESTAMP")
        if expected == "TIMESTAMP":
            return data_type_upper in ("TIMESTAMP",)
        if expected == "INTEGER":
            return data_type_upper in ("INTEGER", "INT", "LONG")
        if expected == "STRING":
            return data_type_upper in ("STRING", "CHAR", "VARCHAR", "TEXT")
        if expected == "BOOLEAN":
            return data_type_upper in ("BOOLEAN",)

        return data_type_upper == expected


class DomainTypeInference:
    def __init__(self, registry: DomainTypeRegistry | None = None) -> None:
        self.logger = logging.getLogger(self.__class__.__name__)
        self.registry = registry or DomainTypeRegistry()

    def infer_domain_type(
        self,
        column_name: str,
        description: str | None = None,
        sample_values: list[str] | None = None,
        data_type: str | None = None,
    ) -> tuple[str | None, float]:
        candidates = self._score_all_candidates(
            column_name, description, sample_values, data_type
        )

        if not candidates:
            return None, 0.0

        best_match = max(candidates.items(), key=lambda x: x[1])
        return best_match[0], best_match[1]

    def infer_with_explanation(
        self,
        column_name: str,
        data_type: str | None = None,
        description: str | None = None,
        sample_values: list[str] | None = None,
    ) -> InferenceResult:
        candidates = self._score_all_candidates(
            column_name, description, sample_values, data_type
        )

        if not candidates:
            return InferenceResult(
                domain_type=None,
                confidence=0.0,
                explanation="No matching domain type found for column name patterns, "
                "description keywords, or sample values.",
            )

        sorted_candidates = sorted(candidates.items(), key=lambda x: x[1], reverse=True)
        best_name, best_score = sorted_candidates[0]

        explanation_parts = self._build_explanation(
            best_name, column_name, description, sample_values
        )
        explanation = "; ".join(explanation_parts)

        runner_up = None
        runner_up_confidence = 0.0
        if len(sorted_candidates) > 1:
            runner_up, runner_up_confidence = sorted_candidates[1]

        return InferenceResult(
            domain_type=best_name,
            confidence=best_score,
            explanation=explanation,
            runner_up=runner_up,
            runner_up_confidence=runner_up_confidence,
        )

    def _score_all_candidates(
        self,
        column_name: str,
        description: str | None,
        sample_values: list[str] | None,
        data_type: str | None,
    ) -> dict[str, float]:
        candidates: dict[str, float] = {}
        for domain_type_name in self.registry.list_domain_types():
            score = self._score_domain_type(
                domain_type_name,
                column_name,
                description,
                sample_values,
                data_type,
            )
            if score > 0.0:
                candidates[domain_type_name] = score
        return candidates

    def _build_explanation(
        self,
        domain_type: str,
        column_name: str,
        description: str | None,
        sample_values: list[str] | None,
    ) -> list[str]:
        dt = self.registry.get_domain_type(domain_type)
        if not dt or "detection" not in dt:
            return [f"Matched domain type '{domain_type}'"]

        detection = dt["detection"]
        parts: list[str] = []

        if "column_name_patterns" in detection:
            expanded_names = expand_column_name(column_name)
            for expanded in expanded_names:
                name_lower = expanded.lower()
                for pattern in detection["column_name_patterns"]:
                    if pattern.lower() in name_lower or self._fuzzy_match(
                        pattern.lower(), name_lower
                    ):
                        if expanded == column_name.lower():
                            parts.append(
                                f"Column name '{column_name}' matched pattern '{pattern}'"
                            )
                        else:
                            parts.append(
                                f"Column name '{column_name}' (expanded to '{expanded}') "
                                f"matched pattern '{pattern}'"
                            )
                        break
                if parts:
                    break

        if description and "description_keywords" in detection:
            desc_lower = description.lower()
            for keyword in detection["description_keywords"]:
                if keyword.lower() in desc_lower:
                    parts.append(f"Description matched keyword '{keyword}'")
                    break

        if sample_values and "sample_value_pattern" in detection:
            pattern = detection["sample_value_pattern"]
            if pattern:
                try:
                    regex = re.compile(pattern)
                    matches = sum(1 for v in sample_values if regex.match(str(v)))
                    if matches >= len(sample_values) * 0.7:
                        parts.append(
                            f"Sample values matched pattern '{pattern}' "
                            f"({matches}/{len(sample_values)})"
                        )
                except re.error:
                    pass

        if not parts:
            parts.append(f"Matched domain type '{domain_type}'")

        return parts

    def _score_domain_type(
        self,
        domain_type: str,
        column_name: str,
        description: str | None,
        sample_values: list[str] | None,
        data_type: str | None,
    ) -> float:
        dt = self.registry.get_domain_type(domain_type)
        if not dt or "detection" not in dt:
            return 0.0

        detection = dt["detection"]
        score = 0.0
        max_score = 0.0

        if "column_name_patterns" in detection:
            max_score += 0.6
            expanded_names = expand_column_name(column_name)
            matched = False
            for expanded in expanded_names:
                name_lower = expanded.lower()
                for pattern in detection["column_name_patterns"]:
                    if pattern.lower() in name_lower or self._fuzzy_match(
                        pattern.lower(), name_lower
                    ):
                        score += 0.6
                        matched = True
                        break
                if matched:
                    break

        if description and "description_keywords" in detection:
            max_score += 0.2
            desc_lower = description.lower()
            for keyword in detection["description_keywords"]:
                if keyword.lower() in desc_lower:
                    score += 0.2
                    break

        if sample_values and "sample_value_pattern" in detection:
            pattern = detection["sample_value_pattern"]
            if pattern:
                max_score += 0.2
                try:
                    regex = re.compile(pattern)
                    matches = sum(1 for v in sample_values if regex.match(str(v)))
                    if matches >= len(sample_values) * 0.7:
                        score += 0.2
                except re.error:
                    pass

        if max_score > 0:
            score = score / max_score
        return score

    @staticmethod
    def _fuzzy_match(pattern: str, text: str, _threshold: float = 0.7) -> bool:
        segments = text.split("_")
        return pattern in segments


__all__ = [
    "COMMON_ABBREVIATIONS",
    "DomainTypeInference",
    "DomainTypeRegistry",
    "InferenceResult",
    "expand_column_name",
]
