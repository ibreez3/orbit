const COPY = {
  'zh-CN': {
    metaTitle: 'Hostwren | 面向多台服务器的原生 SSH 工作台',
    metaDesc: 'Hostwren (Orbit) 将原生 SSH 终端、SFTP、实时资源监控、数据库、OPP v1.0 插件生态与可控 AI Agent 收进同一套 Rust 驱动的桌面应用。',
    nav: {
      workbenches: '工作台',
      ai: 'AI 与 MCP',
      plugins: '插件',
      security: '安全',
      download: '下载'
    },
    hero: {
      title: '面向多台服务器的原生 SSH 工作台',
      subtitle: '将终端、SFTP、实时监控、数据库、插件与可控 AI 收进同一套 Rust 驱动的桌面应用。',
      cta: '下载 Hostwren',
      meta: 'GitHub Releases 最新版 · macOS Apple Silicon 与 Windows x64 · MIT 开源'
    },
    showcase: {
      tabs: {
        workspace: 'SSH 与 SFTP',
        ai: 'AI Agent',
        docker: 'Docker 插件',
        monitor: '资源监控',
        snippets: '命令片段'
      },
      captions: {
        workspace: '同一窗口内并行管理多台服务器终端、分屏会话与右侧 SFTP 文件抽屉。',
        ai: '流式 AI 运维工作台支持只读自动审批与高危写命令二次确认，命令执行与终端上下文隔离。',
        docker: 'OPP v1.0 Docker 运维工作台支持容器、镜像、Compose、卷与网络的表格多选与批量操作。',
        monitor: '无需在目标主机安装 Agent，经现有 SSH 通道直接采集 CPU、内存、全分区磁盘与网络诊断。',
        snippets: '支持 {{host}}、{{user}}、{{port}} 等动态参数模板，键盘呼出即填即发。'
      }
    },
    arch: {
      heading: '原生桌面性能，一套 Rust 核心驱动双端',
      intro: '告别沉重的 Electron 封装。macOS 与 Windows 各自采用原生界面层，底层 SSH、SFTP、本地加密存储、插件宿主与数据库引擎全部共享同一套 Rust 核心。',
      rows: {
        macos: {
          title: 'macOS 原生体验',
          desc: '基于 SwiftUI、AppKit 与 Metal GPU 加速的 SwiftTerm 终端，高吞吐日志输出依然跟手。'
        },
        windows: {
          title: 'Windows 跨端同步',
          desc: '基于 Tauri 与 React 构建轻量客户端，直接复用同一套 Rust 引擎、插件协议与安全模型。'
        },
        rust: {
          title: 'orbit-core 统一核心',
          desc: '通过 C ABI 桥接会话池、跳板机隧道、SQLite 加密仓库、OPP v1.0 插件运行时与 Agent 网关。'
        }
      }
    },
    workbenches: {
      heading: '日常运维所需的工具，都在同一个窗口里',
      sftp: {
        title: 'SFTP 文件管理与远程编辑',
        desc: '支持侧栏抽屉或独立标签页切换，内置目录缓存、打包传输、拖拽上传与实时进度条。双击配置或脚本文件即可直接在内置编辑器中修改并经 SFTP 写回服务器。',
        b1: '右侧与底部抽屉自由切换，终端操作与文件管理同步对照',
        b2: '流式传输引擎处理大目录打包上传与断点清理',
        b3: '内置文本编辑器支持常见代码与配置文件高亮'
      },
      monitor: {
        title: '四页签服务器监控与诊断',
        desc: '无需在远端安装任何守护进程或 Agent。直接通过既有 SSH 通道采集 Linux 主机的 CPU、内存、全磁盘分区、进程排行、监听端口以及 Ping / Traceroute 诊断数据。',
        b1: 'CPU、内存与网络实时趋势图，异常波动一眼定位',
        b2: '端口监听列表清晰呈现进程名、PID 与监听地址',
        b3: '内置网络连通性排查，快速区分本机与远端链路故障',
        tabs: {
          overview: '概览与磁盘',
          ports: '端口监听',
          network: '网络诊断'
        }
      },
      custom: {
        title: '批量运维、数据库与高度可定制终端',
        desc: '把常用运维动作沉淀在同一个工作台里，既有工程化效率，也有趁手的终端细节。',
        tabs: {
          themes: '8 套主题与导入',
          highlights: '关键词正则高亮'
        },
        r1: {
          title: '多会话广播、批量执行与动态片段',
          desc: '支持跨服务器并发执行与超时取消；命令片段支持 {{host}}、{{user}}、{{port}}、{{server_name}} 与 {{group}} 变量替换。'
        },
        r2: {
          title: '远程数据库、跳板机与端口转发',
          desc: '内置 SQLite（经 SSH）、MySQL、PostgreSQL 只读查询与导入备份；支持堡垒机链路和 -L / -R / -D 隧道规则。'
        },
        r3: {
          title: '主题导入与正则表达式日志高亮',
          desc: '内置 8 套主题配色，支持直接导入 Ghostty 与 iTerm2 配色方案，并用正则为终端日志错误与状态关键字着色。'
        }
      }
    },
    ai: {
      heading: 'AI 协助运维，权限与凭据始终在你手里',
      desc: '内置流式 AI Agent 工作台支持任意兼容 OpenAI 的模型端点（OpenAI、DeepSeek、Qwen、Kimi、Ollama），并在本地通过多段 Shell 安全分类器隔离执行；也可按服务器开启本地网关，让 Claude Code 与 Codex 在不接触密码与私钥的前提下协同排障。',
      policies: {
        title: '三档执行策略与多段命令分类',
        desc: '在「每次询问」「自动审批只读」与「完全执行」之间按会话切换，思考过程与命令执行结果以折叠卡片呈现并记入审计轨迹。'
      },
      gateway: {
        title: '仅本机 Unix Socket 网关',
        desc: '网关监听权限为 0600 的本机 agent.sock，不开放任何 TCP 端口。写操作需单次确认的会话级授权，且可随时撤销。'
      },
      notes: {
        claude: '先在 Hostwren「设置 → AI Agent」开启网关并逐台授权服务器，首次接入会弹出人工确认框。',
        codex: '将上述配置加入 ~/.codex/config.toml 后，Codex 即可通过受控 MCP 工具读取状态或发起待批准的写操作。',
        cli: '不支持 MCP 的工具可直接调用 orbit-cli，长任务自动返回 jobId 用于状态轮询或取消。'
      }
    },
    plugins: {
      heading: '跨平台插件生态，从 Docker 到云主机开箱即用',
      intro: '由 Rust 宿主统一承载的 OPP v1.0 协议同时支持 macOS 与 Windows。既可以通过零代码 YAML 扩展日志高亮与命令片段，也能用任意语言编写进程外 JSON-RPC 2.0 插件并通过原生表格、多选批量栏和表单块直接渲染。',
      items: {
        official: {
          title: '官方插件集合',
          desc: '内置 Docker 运维工作台（容器、镜像、Compose、卷与网络、系统清理）、阿里云 ECS 与安全组、腾讯云 CVM、日志高亮与排查片段包。'
        },
        security: {
          title: '完整校验与私有源',
          desc: '在线市场接入 ibreez3/orbit-plugins，强制执行 SHA-256 校验与防 Zip-Slip 检查；支持 GitHub 链接、本地目录及企业内网 registry.json 私有源，插件密钥独立存于 AES-256-GCM Vault。'
        }
      },
      links: {
        marketplace: '浏览插件市场',
        guide: '阅读插件开发手册'
      }
    },
    security: {
      heading: '凭据留在本地，每次变更都可审计',
      items: {
        hostkey: {
          title: '严格的主机指纹核验',
          desc: '直连、跳板机与隧道目标均在认证前校验 SHA256 公钥指纹。首次连接须确认信任；指纹发生变更时默认阻断并要求二次核对，不自动导入系统 known_hosts。'
        },
        vault: {
          title: 'AES-256-GCM 本地加密',
          desc: '服务器密码、SSH 私钥以及每个插件独立的 Vault 密钥全部以 AES-256-GCM 加密落盘，随机密钥保存在权限受限的本地 orbit.key 文件中，绝不离开本机。'
        },
        agent: {
          title: '逐台开放与会话级写授权',
          desc: '外部 MCP 或 CLI Agent 仅能访问你显式开放的服务器列表；任何写操作都会触发人工授权面板，授权范围严格绑定到单一会话与单一目标主机。'
        },
        audit: {
          title: '全链路本地审计记录',
          desc: 'AI Agent 的每次调用都会记录至本机 audit.log，内嵌安全分类与脱敏策略，确保敏感环境变量与密钥不会被写入模型上下文。'
        }
      }
    },
    download: {
      heading: '安装 Hostwren',
      subtitle: '最新版本已发布在 GitHub Releases，开源协议为 MIT。',
      ctaMac: '下载 macOS 安装包 (DMG)',
      ctaWin: '下载 Windows 安装包 (EXE)',
      reqMac: '适用 macOS 13.0 及以上 Apple Silicon (arm64) 设备 · 文件名 Orbit-vX.Y.Z-AppleSilicon.dmg',
      reqWin: '适用 Windows 10 / 11 (x64) 签名 NSIS 安装包 · 文件名 Orbit-vX.Y.Z-Windows-x64-setup.exe',
      gatekeeper: '当前发布包使用临时签名（ad-hoc），暂未 Apple 公证。首次打开请右键「打开」，或在终端清除隔离属性：',
      allReleases: '查看全部历史版本与校验说明'
    },
    footer: {
      naming: 'Hostwren 为桌面应用产品品牌；开源仓库 ibreez3/orbit、安装包前缀、orbit-cli / orbit-mcp 与 OPP v1.0 插件生态沿用 Orbit 命名。',
      releases: '版本发布',
      plugins: '插件市场',
      pluginGuide: '插件手册',
      agentSetup: 'MCP 接入',
      security: '安全策略'
    },
    common: {
      copy: '复制',
      copied: '已复制'
    }
  },
  en: {
    metaTitle: 'Hostwren | A native SSH workspace built for daily server operations',
    metaDesc: 'Hostwren (Orbit) combines native SSH terminals, SFTP, live monitoring, databases, OPP v1.0 plugins, and controlled AI operations on one Rust core.',
    nav: {
      workbenches: 'Workbenches',
      ai: 'AI & MCP',
      plugins: 'Plugins',
      security: 'Security',
      download: 'Download'
    },
    hero: {
      title: 'A native SSH workspace built for daily server operations',
      subtitle: 'Terminal, SFTP, live monitoring, databases, plugins, and controlled AI in one Rust-powered desktop app.',
      cta: 'Download Hostwren',
      meta: 'Latest on GitHub Releases · macOS Apple Silicon & Windows x64 · MIT Open Source'
    },
    showcase: {
      tabs: {
        workspace: 'SSH & SFTP',
        ai: 'AI Agent',
        docker: 'Docker Plugin',
        monitor: 'Resource Monitor',
        snippets: 'Snippets'
      },
      captions: {
        workspace: 'Run multi-server terminal tabs and split panes alongside the docked SFTP drawer.',
        ai: 'Streaming AI workbench with read-only auto-approval, write confirmation, and isolated command execution.',
        docker: 'OPP v1.0 Docker workbench with native multi-select tables and batch lifecycle actions.',
        monitor: 'Agentless Linux telemetry over SSH for CPU, memory, disk partitions, and network diagnostics.',
        snippets: 'Parameter templates with {{host}}, {{user}}, and {{port}} variables ready from your keyboard.'
      }
    },
    arch: {
      heading: 'Native desktop craft powered by one shared Rust core',
      intro: 'Built without Electron overhead. macOS and Windows each ship native UI layers while sharing the exact same Rust engine for SSH, SFTP, encrypted storage, plugins, and databases.',
      rows: {
        macos: {
          title: 'Native macOS client',
          desc: 'SwiftUI, AppKit, and Metal-backed SwiftTerm keep high-throughput logs crisp and responsive.'
        },
        windows: {
          title: 'Native-grade Windows client',
          desc: 'Built with Tauri and React, sharing the exact Rust core, plugin protocol, and security boundaries.'
        },
        rust: {
          title: 'Unified orbit-core engine',
          desc: 'Exposes session pools, bastion TCP tunnels, encrypted SQLite storage, OPP v1.0 runtime, and the agent gateway via C ABI.'
        }
      }
    },
    workbenches: {
      heading: 'Every daily server tool in a single focused window',
      sftp: {
        title: 'SFTP file manager and remote editing',
        desc: 'Switch seamlessly between a side drawer and a full tab with directory caching, packed transfers, and drag-and-drop uploads. Open remote config or source files directly in the built-in editor and save back over SFTP.',
        b1: 'Dock SFTP beside or below your terminal without losing shell context',
        b2: 'Streaming transfers handle nested directories and progress tracking cleanly',
        b3: 'Edit remote configs and scripts with syntax highlighting'
      },
      monitor: {
        title: 'Four-tab Linux monitoring and diagnostics',
        desc: 'Inspect CPU, memory, disk partitions, top processes, listening ports, and Ping or Traceroute diagnostics directly over SSH with zero remote daemon installation.',
        b1: 'Live trend charts reveal CPU, memory, and network spikes at a glance',
        b2: 'Listening ports table maps active sockets to process names and PIDs',
        b3: 'Run Ping and Traceroute checks inside the active session',
        tabs: {
          overview: 'Overview & Disk',
          ports: 'Listening Ports',
          network: 'Network Diagnostics'
        }
      },
      custom: {
        title: 'Batch execution, databases, and tailored terminals',
        desc: 'Keep repetitive fleet work and terminal ergonomics close at hand in one workspace.',
        tabs: {
          themes: 'Themes & Import',
          highlights: 'Keyword Highlights'
        },
        r1: {
          title: 'Multi-session broadcast, batch runs, and snippets',
          desc: 'Execute commands across multiple servers with timeout and cancellation controls, or expand {{host}}, {{user}}, {{port}}, {{server_name}}, and {{group}} templates.'
        },
        r2: {
          title: 'Remote databases, jump hosts, and port forwarding',
          desc: 'Query SQLite over SSH, MySQL, and PostgreSQL with read-only safeguards and import/backup tools alongside bastion chains and -L / -R / -D tunnels.'
        },
        r3: {
          title: 'Theme import and regex terminal highlighting',
          desc: 'Includes 8 built-in themes, Ghostty and iTerm2 color import, and regular-expression keyword highlighting for live logs.'
        }
      }
    },
    ai: {
      heading: 'AI operations with credentials and approvals under your control',
      desc: 'Use any OpenAI-compatible model endpoint (OpenAI, DeepSeek, Qwen, Kimi, Ollama) in the built-in streaming workbench, or enable the local gateway so Claude Code and Codex can inspect hosts without ever seeing passwords or keys.',
      policies: {
        title: 'Three execution policies and shell safety classifier',
        desc: 'Switch per session between Ask Every Time, Auto-Approve Safe, and Full Auto, with collapsible command cards and reasoning blocks.'
      },
      gateway: {
        title: 'Local-only Unix socket gateway',
        desc: 'Listens only on a 0600 Unix socket (agent.sock) with zero open TCP ports. Write actions require explicit session-scoped approval.'
      },
      notes: {
        claude: 'Enable the gateway in Settings -> AI Agent and expose servers individually; first access requires approval inside Hostwren.',
        codex: 'Add this block to ~/.codex/config.toml so Codex can run approved read and write operations through orbit-mcp.',
        cli: 'Agents without MCP support can call orbit-cli directly; long-running commands return a jobId for status polling or cancellation.'
      }
    },
    plugins: {
      heading: 'Cross-platform plugin ecosystem ready for Docker and cloud hosts',
      intro: 'The Rust PluginHost powers OPP v1.0 uniformly on macOS and Windows. Author zero-code L1 YAML packs or out-of-process L2 JSON-RPC 2.0 plugins rendered with native multi-select tables and batch action bars.',
      items: {
        official: {
          title: 'Official plugin suite',
          desc: 'Includes Docker Workbench (containers, images, Compose, volumes, networks, system prune), Aliyun ECS & Security Group, Tencent Cloud CVM, and Log Highlight Pack.'
        },
        security: {
          title: 'Integrity checks and private registries',
          desc: 'Online marketplace connects to ibreez3/orbit-plugins with mandatory SHA-256 verification and Zip-Slip checks, plus GitHub URLs, local folders, and private enterprise registry.json sources backed by isolated AES-256-GCM Vault namespaces.'
        }
      },
      links: {
        marketplace: 'Browse plugin marketplace',
        guide: 'Read plugin guide'
      }
    },
    security: {
      heading: 'Credentials stay local and every change is auditable',
      items: {
        hostkey: {
          title: 'Strict SSH host-key verification',
          desc: 'Direct hosts, bastions, and tunneled targets verify SHA256 fingerprints before authentication. Changed keys block automatically until reviewed and confirmed twice.'
        },
        vault: {
          title: 'Local AES-256-GCM encryption',
          desc: 'Passwords, private keys, and per-plugin Vault secrets are encrypted locally using a random key in user-restricted orbit.key and are never exposed to AI agents.'
        },
        agent: {
          title: 'Per-server exposure and session grants',
          desc: 'External MCP and CLI agents only reach servers you explicitly expose. Write commands trigger an interactive approval prompt bound to one session and one server.'
        },
        audit: {
          title: 'Complete local audit trail',
          desc: 'Every agent call is written to audit.log locally with secret redaction and shell command classification.'
        }
      }
    },
    download: {
      heading: 'Install Hostwren',
      subtitle: 'The latest release is available on GitHub Releases under the MIT License.',
      ctaMac: 'Download for macOS (DMG)',
      ctaWin: 'Download for Windows (EXE)',
      reqMac: 'macOS 13.0+ on Apple Silicon (arm64) · Orbit-vX.Y.Z-AppleSilicon.dmg',
      reqWin: 'Windows 10 / 11 (x64) signed NSIS installer · Orbit-vX.Y.Z-Windows-x64-setup.exe',
      gatekeeper: 'Release builds use ad-hoc signing and are not Apple-notarized yet. Right-click Hostwren.app -> Open on first launch, or clear quarantine in Terminal:',
      allReleases: 'View all releases and verification notes'
    },
    footer: {
      naming: 'Hostwren is the desktop app brand; the open-source repository (ibreez3/orbit), release assets, orbit-cli / orbit-mcp, and OPP v1.0 plugins use the Orbit name.',
      releases: 'Releases',
      plugins: 'Plugin Marketplace',
      pluginGuide: 'Plugin Guide',
      agentSetup: 'Agent MCP Setup',
      security: 'Security'
    },
    common: {
      copy: 'Copy',
      copied: 'Copied'
    }
  }
};

const SHOWCASE_ITEMS = {
  workspace: {
    src: 'assets/screenshots/workspace-sftp.png',
    title: 'Hostwren · SSH Workspace & SFTP Drawer',
    altZh: 'Hostwren 原生 SSH 工作台与 SFTP 侧栏抽屉',
    altEn: 'Hostwren native SSH workspace with SFTP drawer'
  },
  ai: {
    src: 'assets/screenshots/ai-agent.jpg',
    title: 'Hostwren · AI Agent Operations Workbench',
    altZh: 'Hostwren AI Agent 运维工作台',
    altEn: 'Hostwren AI Agent operations workbench'
  },
  docker: {
    src: 'assets/screenshots/plugin-docker.jpg',
    title: 'Hostwren · Docker Workbench (OPP v1.0)',
    altZh: 'Hostwren Docker 运维插件工作台',
    altEn: 'Hostwren Docker plugin workbench'
  },
  monitor: {
    src: 'assets/screenshots/monitor-overview.png',
    title: 'Hostwren · Linux Resource Monitor',
    altZh: 'Hostwren 服务器资源监控概览',
    altEn: 'Hostwren server resource monitor overview'
  },
  snippets: {
    src: 'assets/screenshots/snippets-terminal.jpg',
    title: 'Hostwren · Dynamic Command Snippets',
    altZh: 'Hostwren 动态参数命令片段浮层',
    altEn: 'Hostwren command snippets popover'
  }
};

const MONITOR_IMAGES = {
  overview: 'assets/screenshots/monitor-overview.png',
  ports: 'assets/screenshots/monitor-ports.png',
  network: 'assets/screenshots/monitor-network.png'
};

const SETTINGS_IMAGES = {
  themes: 'assets/screenshots/settings-themes.jpg',
  highlights: 'assets/screenshots/settings-highlights.jpg'
};

const AGENT_SNIPPETS = {
  claude: 'claude mcp add hostwren -- /Applications/Hostwren.app/Contents/MacOS/orbit-mcp',
  codex: '[mcp_servers.hostwren]\ncommand = "/Applications/Hostwren.app/Contents/MacOS/orbit-mcp"',
  cli: '/Applications/Hostwren.app/Contents/MacOS/orbit-cli auth --client "My Agent"\n/Applications/Hostwren.app/Contents/MacOS/orbit-cli servers\n/Applications/Hostwren.app/Contents/MacOS/orbit-cli exec --server "prod-1" --mode read -- "docker ps"'
};

const DOWNLOAD_TARGETS = {
  macos: {
    href: 'https://github.com/ibreez3/orbit/releases/latest',
    ctaKey: 'download.ctaMac',
    reqKey: 'download.reqMac',
    showGatekeeper: true
  },
  windows: {
    href: 'https://github.com/ibreez3/orbit/releases/latest',
    ctaKey: 'download.ctaWin',
    reqKey: 'download.reqWin',
    showGatekeeper: false
  }
};

let currentLang = 'zh-CN';
let activeShowcase = 'workspace';
let activeAgent = 'claude';
let activeOs = /Windows/i.test(navigator.userAgent) ? 'windows' : 'macos';

function getValueByPath(obj, path) {
  return path.split('.').reduce((acc, part) => (acc && acc[part] !== undefined ? acc[part] : null), obj);
}

function setActiveTab(containerSelector, attrName, value) {
  const container = document.querySelector(containerSelector);
  if (!container) return;
  container.querySelectorAll('[role="tab"]').forEach((btn) => {
    const match = btn.getAttribute(attrName) === value;
    btn.classList.toggle('is-active', match);
    btn.setAttribute('aria-selected', match ? 'true' : 'false');
  });
}

function updateShowcase(key) {
  const item = SHOWCASE_ITEMS[key];
  if (!item) return;
  activeShowcase = key;
  setActiveTab('#hero-tabs', 'data-showcase', key);

  const img = document.getElementById('hero-showcase-img');
  const titleEl = document.getElementById('hero-frame-title');
  const captionEl = document.getElementById('hero-showcase-caption');

  if (img) {
    img.src = item.src;
    img.alt = currentLang === 'en' ? item.altEn : item.altZh;
  }
  if (titleEl) {
    titleEl.textContent = item.title;
  }
  if (captionEl) {
    const text = getValueByPath(COPY[currentLang], `showcase.captions.${key}`);
    if (text) captionEl.textContent = text;
  }
}

function updateMonitor(key) {
  const src = MONITOR_IMAGES[key];
  const img = document.getElementById('monitor-img');
  if (!src || !img) return;
  setActiveTab('#monitor-tabs', 'data-monitor', key);
  img.src = src;
}

function updateSettings(key) {
  const src = SETTINGS_IMAGES[key];
  const img = document.getElementById('settings-img');
  if (!src || !img) return;
  setActiveTab('#settings-tabs', 'data-settings', key);
  img.src = src;
}

function updateAgent(key) {
  const code = AGENT_SNIPPETS[key];
  if (!code) return;
  activeAgent = key;
  setActiveTab('#agent-tabs', 'data-agent', key);

  const codeEl = document.getElementById('agent-code');
  const noteEl = document.getElementById('agent-note');
  if (codeEl) codeEl.textContent = code;
  if (noteEl) {
    const text = getValueByPath(COPY[currentLang], `ai.notes.${key}`);
    if (text) noteEl.textContent = text;
  }
}

function updateOs(os) {
  const target = DOWNLOAD_TARGETS[os];
  if (!target) return;
  activeOs = os;
  setActiveTab('#os-tabs', 'data-os', os);

  const cta = document.getElementById('download-cta');
  const req = document.getElementById('download-req');
  const gatekeeper = document.getElementById('gatekeeper-box');

  if (cta) {
    cta.href = target.href;
    cta.textContent = getValueByPath(COPY[currentLang], target.ctaKey) || '';
  }
  if (req) {
    req.textContent = getValueByPath(COPY[currentLang], target.reqKey) || '';
  }
  if (gatekeeper) {
    gatekeeper.hidden = !target.showGatekeeper;
  }
}

function applyLanguage(lang) {
  currentLang = COPY[lang] ? lang : 'zh-CN';
  const dict = COPY[currentLang];

  document.documentElement.lang = currentLang;
  document.title = dict.metaTitle;
  const metaDesc = document.querySelector('meta[name="description"]');
  if (metaDesc) metaDesc.setAttribute('content', dict.metaDesc);

  document.querySelectorAll('[data-i18n]').forEach((el) => {
    const key = el.getAttribute('data-i18n');
    const val = getValueByPath(dict, key);
    if (val !== null) {
      el.textContent = val;
    }
  });

  const langBtn = document.getElementById('lang-toggle');
  if (langBtn) {
    langBtn.textContent = currentLang === 'zh-CN' ? 'EN' : '中文';
  }

  updateShowcase(activeShowcase);
  updateAgent(activeAgent);
  updateOs(activeOs);

  try {
    localStorage.setItem('hostwren_lang', currentLang);
  } catch {
    // Ignore storage restrictions
  }
}

async function copyText(text, button) {
  const dict = COPY[currentLang];
  try {
    await navigator.clipboard.writeText(text);
    const original = dict.common.copy;
    button.textContent = dict.common.copied;
    window.setTimeout(() => {
      button.textContent = COPY[currentLang].common.copy || original;
    }, 1500);
  } catch {
    // Fallback selection if clipboard is unavailable
    const range = document.createRange();
    const target = button.id === 'agent-copy-btn'
      ? document.getElementById('agent-code')
      : document.getElementById('gatekeeper-code');
    if (target) {
      range.selectNodeContents(target);
      const sel = window.getSelection();
      if (sel) {
        sel.removeAllRanges();
        sel.addRange(range);
      }
    }
  }
}

function initHeaderScroll() {
  const header = document.getElementById('site-header');
  if (!header) return;
  const sync = () => {
    header.classList.toggle('is-scrolled', window.scrollY > 24);
  };
  sync();
  window.addEventListener('scroll', sync, { passive: true });
}

function initMobileMenu() {
  const toggle = document.getElementById('menu-toggle');
  const nav = document.getElementById('mobile-nav');
  if (!toggle || !nav) return;

  toggle.addEventListener('click', () => {
    const nextOpen = nav.hidden;
    nav.hidden = !nextOpen;
    toggle.setAttribute('aria-expanded', nextOpen ? 'true' : 'false');
  });

  nav.querySelectorAll('a').forEach((link) => {
    link.addEventListener('click', () => {
      nav.hidden = true;
      toggle.setAttribute('aria-expanded', 'false');
    });
  });
}

function bindTabs() {
  document.getElementById('hero-tabs')?.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-showcase]');
    if (btn) updateShowcase(btn.getAttribute('data-showcase'));
  });

  document.getElementById('monitor-tabs')?.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-monitor]');
    if (btn) updateMonitor(btn.getAttribute('data-monitor'));
  });

  document.getElementById('settings-tabs')?.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-settings]');
    if (btn) updateSettings(btn.getAttribute('data-settings'));
  });

  document.getElementById('agent-tabs')?.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-agent]');
    if (btn) updateAgent(btn.getAttribute('data-agent'));
  });

  document.getElementById('os-tabs')?.addEventListener('click', (e) => {
    const btn = e.target.closest('[data-os]');
    if (btn) updateOs(btn.getAttribute('data-os'));
  });

  document.getElementById('agent-copy-btn')?.addEventListener('click', (e) => {
    copyText(AGENT_SNIPPETS[activeAgent], e.currentTarget);
  });

  document.getElementById('gatekeeper-copy-btn')?.addEventListener('click', (e) => {
    const code = document.getElementById('gatekeeper-code')?.textContent || '';
    copyText(code, e.currentTarget);
  });

  document.getElementById('lang-toggle')?.addEventListener('click', () => {
    applyLanguage(currentLang === 'zh-CN' ? 'en' : 'zh-CN');
  });
}

document.addEventListener('DOMContentLoaded', () => {
  initHeaderScroll();
  initMobileMenu();
  bindTabs();

  let savedLang = 'zh-CN';
  try {
    const stored = localStorage.getItem('hostwren_lang');
    if (stored && COPY[stored]) savedLang = stored;
  } catch {
    // Ignore storage restrictions
  }
  applyLanguage(savedLang);
});
