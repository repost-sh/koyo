use crate::support::{CheckCase, assert_check_cases};

const FOUND: &[CheckCase] = &[
    CheckCase {
        name: "line-comment",
        file: "Case.swift",
        source: "// hello\nlet a = 1\n",
        findings: &["Case.swift:1:1: comment: // hello"],
    },
    CheckCase {
        name: "trailing-line-comment",
        file: "Case.swift",
        source: "let a = 1 // after\n",
        findings: &["Case.swift:1:11: comment: // after"],
    },
    CheckCase {
        name: "block-comment",
        file: "Case.swift",
        source: "/* hello */\nlet a = 1\n",
        findings: &["Case.swift:1:1: comment: /* hello */"],
    },
    CheckCase {
        name: "comment-inside-a-type",
        file: "Case.swift",
        source: "struct S {\n    // why\n    let a = 1\n}\n",
        findings: &["Case.swift:2:5: comment: // why"],
    },
    CheckCase {
        name: "four-slashes-are-plain",
        file: "Case.swift",
        source: "//// banner\nlet a = 1\n",
        findings: &["Case.swift:1:1: comment: //// banner"],
    },
    CheckCase {
        name: "empty-and-starred-blocks-are-plain",
        file: "Case.swift",
        source: "let a = /**/ 1\n/*** banner ***/\n",
        findings: &[
            "Case.swift:1:9: comment: /**/",
            "Case.swift:2:1: comment: /*** banner ***/",
        ],
    },
    CheckCase {
        name: "a-tools-version-line-past-the-start-is-plain",
        file: "Package.swift",
        source: "import PackageDescription\n// swift-tools-version: 6.2\n",
        findings: &["Package.swift:2:1: comment: // swift-tools-version: 6.2"],
    },
];

const CLEAN: &[CheckCase] = &[
    CheckCase {
        name: "doc-comments",
        file: "Case.swift",
        source: "/// A line.\nlet a = 1\n/** A block. */\nlet b = 2\n",
        findings: &[],
    },
    CheckCase {
        name: "a-manifest-starts-with-its-tools-version",
        file: "Package.swift",
        source: "// swift-tools-version: 6.2\nimport PackageDescription\n",
        findings: &[],
    },
    CheckCase {
        name: "slashes-in-strings",
        file: "Case.swift",
        source: "let a = \"// no\", b = \"/* no */\", c = \"https://x\"\n",
        findings: &[],
    },
];

#[test]
fn swift_comments_are_found_with_line_and_column() {
    assert_check_cases("swift-found", FOUND);
}

#[test]
fn swift_code_doc_comments_and_a_manifests_tools_version_are_clean() {
    assert_check_cases("swift-clean", CLEAN);
}
