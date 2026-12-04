# 任务: Aria2 RPC下载任务调度程序

**输入**: 设计文档来自 `/specs/001-aria2-rpc/`
**前置条件**: plan.md (必需), research.md, data-model.md, contracts/

## Execution Flow (main)
```
1. Load plan.md from feature directory
   → If not found: ERROR "No implementation plan found"
   → Extract: tech stack, libraries, structure
2. Load optional design documents:
   → data-model.md: Extract entities → model tasks
   → contracts/: Each file → contract test task
   → research.md: Extract decisions → setup tasks
3. Generate tasks by category:
   → Setup: project init, dependencies, linting
   → Tests: contract tests, integration tests
   → Core: models, services, CLI commands
   → Integration: DB, middleware, logging
   → Polish: unit tests, performance, docs
4. Apply task rules:
   → Different files = mark [P] for parallel
   → Same file = sequential (no [P])
   → Tests before implementation (TDD)
5. Number tasks sequentially (T001, T002...)
6. Generate dependency graph
7. Create parallel execution examples
8. Validate task completeness:
   → All contracts have tests?
   → All entities have models?
   → All endpoints implemented?
9. Return: SUCCESS (tasks ready for execution)
```

## Format: `[ID] [P?] Description`
- **[P]**: Can run in parallel (different files, no dependencies)
- Include exact file paths in descriptions

## Path Conventions
- **Rust project**: `src/`, `tests/`, `examples/` at repository root
- **Configuration**: `config.json` in project root
- **Dependencies**: defined in `Cargo.toml`

## Phase 3.1: Setup
- [X] T001 创建符合实施计划的Rust项目结构
- [X] T002 初始化Rust项目，添加aria2-rpc, serde, tokio, clap, log/env_logger依赖
- [X] T003 [P] 配置rustfmt和clippy的代码规范和格式化

## Phase 3.2: Tests First (TDD) ⚠️ MUST COMPLETE BEFORE 3.3
**CRITICAL: These tests MUST be written and MUST FAIL before ANY implementation**
- [X] T004 [P] Aria2 RPC通信的合同测试在 tests/contract/test_rpc_client.rs
- [X] T005 [P] DownloadTask模型的单元测试在 tests/unit/test_task_model.rs
- [X] T006 [P] 调度器逻辑的集成测试在 tests/integration/test_scheduler.rs
- [X] T007 [P] CLI命令的集成测试在 tests/integration/test_cli.rs

## Phase 3.3: Core Implementation (ONLY after tests are failing)
- [X] T008 [P] DownloadTask模型实现于src/task_manager.rs
- [X] T009 [P] TaskStatus枚举实现于src/task_manager.rs
- [X] T010 [P] Aria2 RPC客户端实现于src/rpc_client.rs
- [X] T011 [P] 调度配置模型实现于src/config.rs
- [X] T012 [P] 调度器状态模型实现于src/scheduler.rs
- [X] T013 CLI命令结构实现于src/cli.rs
- [X] T014 调度器逻辑实现于src/scheduler.rs
- [X] T015 任务管理器服务实现于src/task_manager.rs
- [X] T016 配置管理实现于src/config.rs
- [X] T17 主函数和程序入口实现于src/main.rs

## Phase 3.4: Integration
- [X] T018 连接任务管理器到RPC客户端
- [X] T019 CLI命令到调度器集成
- [X] T020 配置加载到主函数
- [X] T021 状态持久化到文件系统
- [X] T022 错误处理集成

## Phase 3.5: Polish
- [X] T023 [P] 验证的单元测试在tests/unit/test_validation.rs
- [X] T024 性能测试确保RPC调用效率
- [X] T025 [P] 更新文档/README.md
- [X] T026 移除重复代码
- [X] T027 运行手动测试manual-testing.md

## Dependencies
- Setup tasks (T001-T003) before everything
- Tests (T004-T007) before implementation (T008-T017)
- T008-T009 blocks T015
- T010 blocks T014, T018
- T011 blocks T020
- T012 blocks T021
- Implementation before polish (T023-T027)

## Parallel Example
```
# 同时启动 T008-T012:
Task: "DownloadTask模型实现于src/task_manager.rs"
Task: "Aria2 RPC客户端实现于src/rpc_client.rs" 
Task: "调度配置模型实现于src/config.rs"
Task: "调度器状态模型实现于src/scheduler.rs"
Task: "TaskStatus枚举实现于src/task_manager.rs"
```

## Notes
- [P] tasks = 不同文件, 无依赖
- 实现前验证测试是否失败
- 每个任务后提交
- 避免: 模糊任务, 相同文件冲突

## Task Generation Rules
*Applied during main() execution*

1. **From Contracts**:
   - Each contract file → contract test task [P]
   - Each endpoint → implementation task
   
2. **From Data Model**:
   - DownloadTask entity → model creation task [P]
   - TaskStatus enum → model creation task [P]
   - SchedulerConfig entity → model creation task [P]
   - SchedulerState entity → model creation task [P]
   - Aria2StatusResponse entity → model creation task [P]
   
3. **From Research**:
   - CLI commands → CLI implementation tasks
   - Configuration management → config implementation tasks
   - Aria2 RPC methods → RPC client implementation tasks
   
4. **From Quickstart**:
   - 启动Aria2 RPC服务 → integration test [P]
   - 运行调度守护进程 → integration test [P]
   - 添加几个下载任务 → integration test [P]

5. **Ordering**:
   - Setup → Tests → Models → Services → CLI → Integration → Polish
   - Dependencies block parallel execution

6. **Constitution Alignment**:
   - All tasks must adhere to Code Quality Standards
   - Testing tasks required to meet Testing Standards
   - UX tasks must ensure User Experience Consistency
   - Performance tasks must meet Performance Requirements
   - Security tasks for Security and Reliability

## Validation Checklist
*GATE: Checked by main() before returning*

- [ ] All contracts have corresponding tests
- [ ] All entities have model tasks
- [ ] All tests come before implementation
- [ ] Parallel tasks truly independent
- [ ] Each task specifies exact file path
- [ ] No task modifies same file as another [P] task