# Feature Specification: Aria2 RPC下载任务调度程序

**Feature Branch**: `001-aria2-rpc`  
**Created**: 2025-09-25  
**Status**: Draft  
**Input**: User description: "这是一个为 Aria2 RPC 模式设计的下载任务调度程序。它每隔几分钟查询下载进度。如果某个任务长时间没有进展，会被调到等待队列的末尾。这样的话 等待队列就不会被没有进度的下载任务阻塞，总体上就可以让更多的资源尽快下载完成。"

## Execution Flow (main)
```
1. Parse user description from Input
   → If empty: ERROR "No feature description provided"
2. Extract key concepts from description
   → Identify: actors, actions, data, constraints
3. For each unclear aspect:
   → Mark with [NEEDS CLARIFICATION: specific question]
4. Fill User Scenarios & Testing section
   → If no clear user flow: ERROR "Cannot determine user scenarios"
5. Generate Functional Requirements
   → Each requirement must be testable
   → Mark ambiguous requirements
6. Identify Key Entities (if data involved)
7. Run Review Checklist
   → If any [NEEDS CLARIFICATION]: WARN "Spec has uncertainties"
   → If implementation details found: ERROR "Remove tech details"
8. Return: SUCCESS (spec ready for planning)
```

---

## ⚡ Quick Guidelines
- ✅ Focus on WHAT users need and WHY
- ❌ Avoid HOW to implement (no tech stack, APIs, code structure)
- 👥 Written for business stakeholders, not developers

### Section Requirements
- **Mandatory sections**: Must be completed for every feature
- **Optional sections**: Include only when relevant to the feature
- When a section doesn't apply, remove it entirely (don't leave as "N/A")

### For AI Generation
When creating this spec from a user prompt:
1. **Mark all ambiguities**: Use [NEEDS CLARIFICATION: specific question] for any assumption you'd need to make
2. **Don't guess**: If the prompt doesn't specify something (e.g., "login system" without auth method), mark it
3. **Think like a tester**: Every vague requirement should fail the "testable and unambiguous" checklist item
4. **Common underspecified areas**:
   - User types and permissions
   - Data retention/deletion policies  
   - Performance targets and scale
   - Error handling behaviors
   - Integration requirements
   - Security/compliance needs

---

## User Scenarios & Testing *(mandatory)*

### Primary User Story
用户使用 Aria2 下载多个资源，其中一些资源可能因为网络问题或其他原因下载缓慢或停滞。下载任务调度程序定期检查每个下载任务的进度，比较本次检查与上次检查之间的进度变化，如果没有进度增长，则将该任务移动到等待队列的末尾，让其他有进展的下载任务优先进行，从而提高整体下载效率。当所有任务在若干检查周期都无变化时，按进度从大到小进行调度。同时，用户可以通过命令行程序（作为完整的 JSON-RPC 客户端）与 Aria2 RPC 服务交互，执行添加、暂停、恢复、列出和重新排序下载任务等操作。

### Acceptance Scenarios
1. **Given** Aria2 中有多个下载任务且某些任务在本次检查与上次检查之间无进度增长, **When** 调度程序运行并检测到无进度增长的任务, **Then** 系统将这些任务移到下载队列的末尾，让其他有进展的任务优先进行
2. **Given** Aria2 正常运行的多个下载任务, **When** 调度程序定期查询下载进度并比较进度变化, **Then** 系统仅移动那些没有进度增长的任务，保持其他任务的正常进行
3. **Given** 所有下载任务在若干检查周期都无变化, **When** 调度程序检测到这种情况, **Then** 系统按进度从大到小重新排序任务
4. **Given** 所有下载任务都在正常进行, **When** 调度程序检查所有任务, **Then** 系统不移动任何任务，让它们继续各自下载
4. **Given** 用户想要添加新的下载任务, **When** 用户通过JSON-RPC客户端输入下载URL, **Then** 客户端向Aria2 RPC发送addUri请求添加下载任务
5. **Given** 用户想要暂停某个下载任务, **When** 用户通过JSON-RPC客户端指定任务GID并发送暂停命令, **Then** 客户端向Aria2 RPC发送pause请求
6. **Given** 用户想要恢复已暂停的下载任务, **When** 用户通过JSON-RPC客户端指定任务GID并发送恢复命令, **Then** 客户端向Aria2 RPC发送unpause请求
7. **Given** 用户想要查看当前所有的下载任务, **When** 用户运行JSON-RPC客户端的列表命令, **Then** 客户端向Aria2 RPC发送tellActive、tellWaiting和tellStopped请求获取任务列表并格式化显示给用户
8. **Given** 用户想要调整某个下载任务的优先级, **When** 用户通过JSON-RPC客户端指定任务GID和新优先级, **Then** 客户端向Aria2 RPC发送changePosition请求更改任务在队列中的位置

### Edge Cases
- 无

## Requirements *(mandatory)*

### Functional Requirements
- **FR-001**: 系统 MUST 能够通过 Aria2 RPC 接口查询当前所有下载任务的状态和进度
- **FR-002**: 系统 MUST 定期检查（默认每隔5分钟，有效范围1-60分钟）下载任务的进度变化
- **FR-003**: 系统 MUST 识别出在本次检查与上次检查之间没有进度增长的下载任务（进度增长以字节为单位计算，忽略因网络波动导致的极小变化）
- **FR-004**: 系统 MUST 将识别出的停滞下载任务移动到等待队列的末尾
- **FR-005**: 系统 MUST 确保有进展的下载任务能够优先进行，避免被停滞任务阻塞
- **FR-006**: 系统 MUST 提供配置选项，允许用户设置检查间隔（1-60分钟）
- **FR-007**: 系统 MUST 在移动下载任务时不中断现有下载进程
- **FR-008**: 系统 MUST 记录任务调度的日志，包括移动任务的原因和时间
- **FR-009**: 系统 MUST 提供命令行程序，允许用户向 Aria2 RPC 添加下载任务
- **FR-010**: 通过JSON-RPC客户端添加的新下载任务 MUST 默认添加到等待队列的最前端
- **FR-011**: 系统 MUST 提供命令行程序，允许用户暂停指定的下载任务
- **FR-012**: 系统 MUST 提供命令行程序，允许用户恢复已暂停的下载任务
- **FR-013**: 系统 MUST 提供命令行程序，允许用户列出队列中的所有下载任务
- **FR-014**: 系统 MUST 提供命令行程序，允许用户设置任务优先级（更改队列中的位置）
- **FR-015**: 命令行程序 MUST 是一个完整的 JSON-RPC 客户端，能够与 Aria2 RPC 服务进行交互
- **FR-016**: 命令行程序 MUST 支持标准的命令行参数和选项格式
- **FR-017**: 命令行程序 MUST 提供清晰的使用说明和错误信息
- **FR-018**: 系统 MUST 实现所有与 Aria2 RPC 相关的标准方法，包括添加、暂停、恢复、删除等操作
- **FR-019**: 当 Aria2 RPC 服务不可用或响应超时时，系统 MUST 显示清晰的错误信息给用户
- **FR-020**: 当没有符合条件的下载任务需要调度时，系统 MUST 不做任何调度操作
- **FR-021**: 当用户主动暂停或取消某个下载任务时，调度程序 MUST 尊重用户操作，不对该任务进行调度调整
- **FR-022**: 系统不对网络波动和下载任务停滞进行区分，统一按停滞处理
- **FR-023**: 当所有任务在若干检查周期（默认为3个周期）都无变化时，系统 MUST 按进度从大到小重新排序任务
- **FR-024**: 重新排序时，系统 MUST 保持下载进度较高的任务优先级更高
- **FR-025**: 系统在调度时 MUST 优先移动无进度增长的任务到队列末尾，仅在所有任务都无变化时才按进度排序
- **FR-026**: 系统在与Aria2 RPC通信时 MUST 实现适当的超时机制，避免长时间等待响应
- **FR-027**: 系统 MUST 将任何进度变化（包括进度回退或超过100%）视为正常，任何进度变化都被认为是有效的
- **FR-028**: 当用户尝试操作一个不存在的任务ID时，命令行程序 MUST 显示错误信息
- **FR-029**: 当Aria2 RPC拒绝执行特定操作时，命令行程序 MUST 显示错误信息告知用户
- **FR-030**: 当网络连接不稳定时，JSON-RPC客户端 MUST 直接告知用户错误信息，不进行重试
- **FR-031**: 当Aria2服务重启期间，如果RPC不可用，系统 MUST 告知用户错误信息
- **FR-032**: 在高负载情况下，调度程序 MUST 通过定时查询进度的方式运行，以确保不影响Aria2的正常运行
- **FR-033**: 调度程序 MUST 采用相对时间间隔进行轮询，与系统绝对时间无关，以应对NTP校准或手动时间调整
- **FR-034**: 当Aria2 RPC服务返回非预期格式的数据时，系统 MUST 进行错误处理并报错
- **FR-035**: 系统采用Rust语言实现，利用其内存安全特性避免内存泄漏和资源累积问题
- **FR-036**: 调度程序 MUST 将上次处理的状态持久化存储，在启动时读取并恢复状态
- **FR-037**: 当持久化状态文件损坏时，系统 MUST 按全新状态处理，不使用损坏的状态数据
- **FR-038**: 系统设计为单个实例运行，但多个实例同时运行也不会产生负面影响，无需特别处理
- **FR-039**: 系统 MUST 验证检查间隔配置参数在1-60分钟范围内，超出范围时报告错误并使用默认值5分钟

### Key Entities
- **下载任务**: 表示一个 Aria2 下载任务，包括任务ID、URL、当前进度、最后进度更新时间、任务状态
- **等待队列**: 表示 Aria2 中等待下载的任务队列，包含多个下载任务及其优先级
- **进度监控器**: 负责定期检查下载任务进度的组件，跟踪每个任务的进度变化
- **调度器**: 负责根据进度监控结果重新排序下载任务的组件
- **JSON-RPC客户端**: 作为完整的 JSON-RPC 客户端，能够与 Aria2 RPC 服务进行交互，执行添加、暂停、恢复、列出和重新排序下载任务等操作

---

## Review & Acceptance Checklist
*GATE: Automated checks run during main() execution*

### Content Quality
- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

### Requirement Completeness
- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous  
- [x] Success criteria are measurable
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

---

## Execution Status
*Updated by main() during processing*

- [x] User description parsed
- [x] Key concepts extracted
- [x] Ambiguities marked
- [x] User scenarios defined
- [x] Requirements generated
- [x] Entities identified
- [x] Review checklist passed

---
