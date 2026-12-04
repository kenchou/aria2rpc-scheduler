
# Implementation Plan: Aria2 RPC下载任务调度程序

**Branch**: `001-aria2-rpc` | **Date**: 2025-09-25 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `/specs/001-aria2-rpc/spec.md`

## Execution Flow (/plan command scope)
```
1. Load feature spec from Input path
   → If not found: ERROR "No feature spec at {path}"
2. Fill Technical Context (scan for NEEDS CLARIFICATION)
   → Detect Project Type from context (web=frontend+backend, mobile=app+api)
   → Set Structure Decision based on project type
3. Fill the Constitution Check section based on the content of the constitution document.
4. Evaluate Constitution Check section below
   → If violations exist: Document in Complexity Tracking
   → If no justification possible: ERROR "Simplify approach first"
   → Update Progress Tracking: Initial Constitution Check
5. Execute Phase 0 → research.md
   → If NEEDS CLARIFICATION remain: ERROR "Resolve unknowns"
6. Execute Phase 1 → contracts, data-model.md, quickstart.md, agent-specific template file (e.g., `CLAUDE.md` for Claude Code, `.github/copilot-instructions.md` for GitHub Copilot, `GEMINI.md` for Gemini CLI, `QWEN.md` for Qwen Code or `AGENTS.md` for opencode).
7. Re-evaluate Constitution Check section
   → If new violations: Refactor design, return to Phase 1
   → Update Progress Tracking: Post-Design Constitution Check
8. Plan Phase 2 → Describe task generation approach (DO NOT create tasks.md)
9. STOP - Ready for /tasks command
```

**IMPORTANT**: The /plan command STOPS at step 7. Phases 2-4 are executed by other commands:
- Phase 2: /tasks command creates tasks.md
- Phase 3-4: Implementation execution (manual or via tools)

## Summary
实现一个Aria2 RPC下载任务调度程序，主要功能包括：(1)定期检查Aria2下载任务进度，比较本次与上次检查之间的进度变化；(2)如果没有进度增长的任务移动到等待队列末尾，让有进展的任务优先下载；(3)当所有任务在若干检查周期都无变化时，按进度从大到小重新排序；(4)提供完整的JSON-RPC客户端命令行界面，支持添加、暂停、恢复、列出和重新排序下载任务等操作。使用Rust语言实现，配置文件采用JSON格式。

## Technical Context
**Language/Version**: Rust 1.75+  
**Primary Dependencies**: aria2-rpc (for Aria2 communication), serde (for JSON serialization), tokio (async runtime), clap (for CLI parsing), log/env_logger (for logging)
**Storage**: JSON format configuration files, file system for state persistence  
**Testing**: cargo test for unit and integration tests
**Target Platform**: Linux/Unix systems where Aria2 is running
**Project Type**: Single CLI application with background scheduling daemon  
**Performance Goals**: Minimal resource usage, responsive CLI commands, efficient polling of Aria2 status
**Constraints**: Must work with Aria2 RPC interface, configuration in JSON format, daemon mode for scheduling functionality
**Scale/Scope**: Supports hundreds of Aria2 download tasks, minimal memory and CPU usage

## Constitution Check
*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

**Code Quality Standards**: All code must meet high quality standards: follow established style guides, ensure proper documentation, maintain clean architecture, implement proper error handling, and undergo peer review before merging.

**Testing Standards**: Comprehensive test coverage is mandatory: unit tests for all functions, integration tests for workflows, end-to-end tests for critical paths, and performance tests for key operations. All tests must pass before merging.

**User Experience Consistency**: Maintain consistent user experience across all interfaces: unified design patterns, standardized command-line options, predictable behavior, and accessible interfaces that follow established conventions.

**Performance Requirements**: All features must meet defined performance benchmarks: responsive CLI interactions, efficient resource usage, minimal startup times, and optimized data processing operations.

**Security and Reliability**: Ensure secure and reliable operation: input validation, secure data handling, proper authentication when required, and resilience to common failure modes.

## Project Structure

### Documentation (this feature)
```
specs/[###-feature]/
├── plan.md              # This file (/plan command output)
├── research.md          # Phase 0 output (/plan command)
├── data-model.md        # Phase 1 output (/plan command)
├── quickstart.md        # Phase 1 output (/plan command)
├── contracts/           # Phase 1 output (/plan command)
└── tasks.md             # Phase 2 output (/tasks command - NOT created by /plan)
```

### Source Code (repository root)
```
# Option 1: Single Rust project (DEFAULT)
src/
├── main.rs              # Entry point for CLI application
├── lib.rs               # Library module
├── config.rs            # Configuration management with JSON format
├── rpc_client.rs        # Aria2 RPC client implementation
├── scheduler.rs         # Task scheduler logic
├── task_manager.rs      # Download task management
└── cli.rs               # Command-line interface

cargo.toml              # Rust project configuration
cargo.lock              # Dependency lock file

tests/
├── integration/         # Integration tests
├── unit/               # Unit tests
└── contract/           # Contract tests for Aria2 RPC interface

examples/               # Example usage scenarios
└── config.json         # Example configuration file
```

**Structure Decision**: Single Rust project with CLI and daemon functionality

## Phase 0: Outline & Research
1. **Extract unknowns from Technical Context** above:
   - For each NEEDS CLARIFICATION → research task
   - For each dependency → best practices task
   - For each integration → patterns task

2. **Generate and dispatch research agents**:
   ```
   For each unknown in Technical Context:
     Task: "Research {unknown} for {feature context}"
   For each technology choice:
     Task: "Find best practices for {tech} in {domain}"
   ```

3. **Consolidate findings** in `research.md` using format:
   - Decision: [what was chosen]
   - Rationale: [why chosen]
   - Alternatives considered: [what else evaluated]

**Output**: research.md with all NEEDS CLARIFICATION resolved

## Phase 1: Design & Contracts
*Prerequisites: research.md complete*

1. **Extract entities from feature spec** → `data-model.md`:
   - Entity name, fields, relationships
   - Validation rules from requirements
   - State transitions if applicable

2. **Generate API contracts** from functional requirements:
   - For each user action → endpoint
   - Use standard REST/GraphQL patterns
   - Output OpenAPI/GraphQL schema to `/contracts/`

3. **Generate contract tests** from contracts:
   - One test file per endpoint
   - Assert request/response schemas
   - Tests must fail (no implementation yet)

4. **Extract test scenarios** from user stories:
   - Each story → integration test scenario
   - Quickstart test = story validation steps

5. **Update agent file incrementally** (O(1) operation):
   - Run `.specify/scripts/bash/update-agent-context.sh qwen`
     **IMPORTANT**: Execute it exactly as specified above. Do not add or remove any arguments.
   - If exists: Add only NEW tech from current plan
   - Preserve manual additions between markers
   - Update recent changes (keep last 3)
   - Keep under 150 lines for token efficiency
   - Output to repository root

**Output**: data-model.md, /contracts/*, failing tests, quickstart.md, agent-specific file

## Phase 2: Task Planning Approach
*This section describes what the /tasks command will do - DO NOT execute during /plan*

**Task Generation Strategy**:
- Load `.specify/templates/tasks-template.md` as base
- Generate tasks from Phase 1 design docs (contracts, data model, quickstart)
- Each contract → contract test task [P]
- Each entity → model creation task [P] 
- Each user story → integration test task
- Implementation tasks to make tests pass

**Ordering Strategy**:
- TDD order: Tests before implementation 
- Dependency order: Models before services before UI
- Mark [P] for parallel execution (independent files)

**Estimated Output**: 25-30 numbered, ordered tasks in tasks.md

**IMPORTANT**: This phase is executed by the /tasks command, NOT by /plan

## Phase 3+: Future Implementation
*These phases are beyond the scope of the /plan command*

**Phase 3**: Task execution (/tasks command creates tasks.md)  
**Phase 4**: Implementation (execute tasks.md following constitutional principles)  
**Phase 5**: Validation (run tests, execute quickstart.md, performance validation)

## Complexity Tracking
*Fill ONLY if Constitution Check has violations that must be justified*

| Violation | Why Needed | Simpler Alternative Rejected Because |
|-----------|------------|-------------------------------------|
| [e.g., 4th project] | [current need] | [why 3 projects insufficient] |
| [e.g., Repository pattern] | [specific problem] | [why direct DB access insufficient] |


## Progress Tracking
*This checklist is updated during execution flow*

**Phase Status**:
- [x] Phase 0: Research complete (/plan command)
- [x] Phase 1: Design complete (/plan command)
- [x] Phase 2: Task planning complete (/plan command - describe approach only)
- [x] Phase 3: Tasks generated (/tasks command)
- [x] Phase 4: Implementation complete
- [ ] Phase 5: Validation passed

**Gate Status**:
- [x] Initial Constitution Check: PASS
- [x] Post-Design Constitution Check: PASS
- [x] All NEEDS CLARIFICATION resolved
- [ ] Complexity deviations documented

---
*Based on Constitution v1.0.0 - See `/memory/constitution.md`*
