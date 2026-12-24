//! What is known about code: file endings, web endings, folders, programs. The rules in this
//! folder read these and the words around them.

/// File endings that are no English word: "dot py" is a file ending and nothing else.
pub(super) const ENDINGS: &[&str] = &[
    "bash",
    "bat",
    "bmp",
    "cjs",
    "conf",
    "cpp",
    "cs",
    "css",
    "csv",
    "cts",
    "db",
    "doc",
    "docx",
    "ejs",
    "epub",
    "exe",
    "gif",
    "gz",
    "heic",
    "hpp",
    "htm",
    "html",
    "ico",
    "ini",
    "ipynb",
    "jpeg",
    "jpg",
    "js",
    "json",
    "jsonl",
    "jsx",
    "kt",
    "less",
    "md",
    "mdx",
    "mjs",
    "mov",
    "mp3",
    "mp4",
    "mts",
    "otf",
    "pdf",
    "php",
    "plist",
    "png",
    "ppt",
    "pptx",
    "prisma",
    "proto",
    "ps1",
    "psd",
    "py",
    "pyc",
    "rb",
    "rs",
    "rtf",
    "sass",
    "scss",
    "sql",
    "sqlite",
    "srt",
    "svelte",
    "svg",
    "tf",
    "toml",
    "ts",
    "tsv",
    "tsx",
    "ttf",
    "txt",
    "vue",
    "wasm",
    "wav",
    "webm",
    "webp",
    "woff",
    "woff2",
    "xcodeproj",
    "xls",
    "xlsx",
    "xml",
    "yaml",
    "yml",
    "zip",
    "zsh",
];

/// File endings that are words or letters of their own: "the dot go away".
pub(super) const WORD_ENDINGS: &[&str] = &[
    "app", "c", "dart", "example", "ex", "fish", "go", "gradle", "h", "java", "key", "local",
    "lock", "log", "lua", "map", "numbers", "pages", "patch", "pem", "r", "sh", "swift", "tar",
    "test", "text",
];

/// Endings the recognizer writes as a word it knows.
pub(super) const MISHEARD_ENDINGS: &[(&str, &str)] = &[
    ("pie", "py"),
    ("jason", "json"),
    ("tamil", "toml"),
    ("yamel", "yaml"),
];

/// The last part of a web address, where it is no word of its own.
pub(super) const DOMAINS: &[&str] = &["ai", "com", "dev", "edu", "gov", "io", "net", "org"];

/// The same where it is a word or could be: only as the end of a clause, or before a path.
pub(super) const WORD_DOMAINS: &[&str] = &[
    "app", "au", "ca", "cc", "ch", "co", "de", "eu", "fr", "gg", "info", "nl", "sh", "tv", "uk",
    "xyz",
];

/// What "dot com" describes when it is no address.
pub(super) const DOT_COM_THINGS: &[&str] = &[
    "boom",
    "bubble",
    "bust",
    "business",
    "businesses",
    "companies",
    "company",
    "crash",
    "days",
    "era",
    "millionaire",
    "millionaires",
    "name",
    "names",
    "startup",
    "startups",
    "stocks",
    "world",
    "years",
];

pub(super) const MAIL_HOSTS: &[&str] = &[
    "aol",
    "fastmail",
    "gmail",
    "gmx",
    "googlemail",
    "hey",
    "hotmail",
    "icloud",
    "live",
    "outlook",
    "proton",
    "protonmail",
    "yahoo",
    "zoho",
];

/// Words of a sentence that gives a mail address.
pub(super) const MAIL_WORDS: &[&str] = &[
    "address", "bcc", "cc", "contact", "copy", "e-mail", "email", "emails", "forward", "invite",
    "invoice", "mail", "reach", "reply", "send", "sent", "write",
];

/// Files whose name starts with a dot and that nothing else is called.
pub(super) const DOTFILES: &[&str] = &[
    "bash_profile",
    "bashrc",
    "dockerignore",
    "editorconfig",
    "env",
    "envrc",
    "eslintignore",
    "eslintrc",
    "gitattributes",
    "gitconfig",
    "gitignore",
    "gitkeep",
    "gitmodules",
    "npmignore",
    "npmrc",
    "nvmrc",
    "prettierignore",
    "prettierrc",
    "zprofile",
    "zshenv",
    "zshrc",
];

/// Folders whose name starts with a dot, which are words too.
pub(super) const DOT_FOLDERS: &[&str] = &[
    "agents",
    "aws",
    "cache",
    "cargo",
    "claude",
    "codex",
    "config",
    "cursor",
    "docker",
    "git",
    "github",
    "gitlab",
    "husky",
    "idea",
    "local",
    "next",
    "ssh",
    "storybook",
    "vercel",
    "vscode",
];

/// What may follow "dot env".
pub(super) const ENVS: &[&str] = &[
    "ci",
    "development",
    "example",
    "local",
    "production",
    "sample",
    "staging",
    "test",
];

/// Names the recognizer writes as two words.
pub(super) const JOINED: &[(&str, &str, &str)] = &[
    ("bash", "rc", "bashrc"),
    ("docker", "compose", "docker-compose"),
    ("docker", "ignore", "dockerignore"),
    ("editor", "config", "editorconfig"),
    ("git", "attributes", "gitattributes"),
    ("git", "config", "gitconfig"),
    ("git", "hub", "github"),
    ("git", "ignore", "gitignore"),
    ("git", "keep", "gitkeep"),
    ("git", "modules", "gitmodules"),
    ("js", "config", "jsconfig"),
    ("node", "modules", "node_modules"),
    ("npm", "ignore", "npmignore"),
    ("npm", "rc", "npmrc"),
    ("nvm", "rc", "nvmrc"),
    ("package", "lock", "package-lock"),
    ("prettier", "ignore", "prettierignore"),
    ("prettier", "rc", "prettierrc"),
    ("read", "me", "readme"),
    ("rip", "grep", "ripgrep"),
    ("ts", "config", "tsconfig"),
    ("vs", "code", "vscode"),
    ("zsh", "rc", "zshrc"),
];

/// Whole file names that are not written in lower case.
pub(super) const WRITTEN: &[&str] = &[
    "AGENTS.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "CMakeLists.txt",
    "CONTRIBUTING.md",
    "Cargo.lock",
    "Cargo.toml",
    "GEMINI.md",
    "Info.plist",
    "LICENSE.md",
    "LICENSE.txt",
    "Package.swift",
    "README.md",
    "SECURITY.md",
    "SKILL.md",
];

/// What is a product with ".js" at its end.
pub(super) const JS_PRODUCTS: &[(&str, &str)] = &[
    ("chart", "Chart.js"),
    ("d3", "D3.js"),
    ("discord", "discord.js"),
    ("express", "Express.js"),
    ("next", "Next.js"),
    ("node", "Node.js"),
    ("nuxt", "Nuxt.js"),
    ("react", "React.js"),
    ("three", "Three.js"),
    ("3", "Three.js"),
    ("vue", "Vue.js"),
];

/// What a member is called on: "console dot log".
pub(super) const OBJECTS: &[(&str, &str)] = &[
    ("array", "Array"),
    ("axios", "axios"),
    ("console", "console"),
    ("document", "document"),
    ("fs", "fs"),
    ("json", "JSON"),
    ("jason", "JSON"),
    ("math", "Math"),
    ("module", "module"),
    ("np", "np"),
    ("object", "Object"),
    ("os", "os"),
    ("pd", "pd"),
    ("process", "process"),
    ("promise", "Promise"),
    ("props", "props"),
    ("req", "req"),
    ("res", "res"),
    ("self", "self"),
    ("sys", "sys"),
    ("this", "this"),
    ("window", "window"),
];

/// Folders a path starts with.
pub(super) const FOLDERS: &[&str] = &[
    "api",
    "app",
    "apps",
    "assets",
    "bin",
    "build",
    "client",
    "components",
    "config",
    "crates",
    "dist",
    "docs",
    "etc",
    "examples",
    "fixtures",
    "hooks",
    "home",
    "lib",
    "library",
    "node_modules",
    "origin",
    "packages",
    "pages",
    "public",
    "routes",
    "scripts",
    "server",
    "source",
    "src",
    "static",
    "styles",
    "supabase",
    "test",
    "tests",
    "tmp",
    "usr",
    "utils",
    "var",
    "views",
];

/// What a branch name starts with.
pub(super) const BRANCHES: &[&str] = &[
    "bug",
    "bugfix",
    "chore",
    "ci",
    "docs",
    "experiment",
    "feat",
    "feature",
    "fix",
    "hotfix",
    "perf",
    "refactor",
    "release",
    "spike",
    "style",
    "test",
];

/// Words of a sentence about a branch.
pub(super) const BRANCH_WORDS: &[&str] = &[
    "branch", "branches", "called", "checkout", "delete", "git", "merge", "merged", "named",
    "onto", "origin", "pull", "push", "rebase", "switch",
];

/// Words of a sentence about a path or an address.
pub(super) const PATH_WORDS: &[&str] = &[
    "directory",
    "endpoint",
    "endpoints",
    "folder",
    "import",
    "imports",
    "path",
    "paths",
    "redirect",
    "redirects",
    "route",
    "routes",
    "url",
    "urls",
];

/// What stands right after an address: "the slash login page".
pub(super) const PLACES: &[&str] = &[
    "directory",
    "endpoint",
    "folder",
    "handler",
    "page",
    "path",
    "route",
    "screen",
    "url",
    "view",
];

/// The commands of coding assistants.
pub(super) const SLASH_COMMANDS: &[&str] = &[
    "agents",
    "bug",
    "btw",
    "clear",
    "compact",
    "config",
    "context",
    "cost",
    "doctor",
    "effort",
    "exit",
    "export",
    "fast",
    "goal",
    "help",
    "hooks",
    "ide",
    "init",
    "login",
    "logout",
    "loop",
    "mcp",
    "memory",
    "model",
    "new",
    "permissions",
    "plan",
    "plugin",
    "quit",
    "rename",
    "resume",
    "review",
    "rewind",
    "skills",
    "status",
    "statusline",
    "undo",
    "usage",
    "vim",
];

/// Those that take a sentence: "slash compact keep the test results".
pub(super) const COMMANDS_WITH_TEXT: &[&str] = &[
    "btw", "compact", "effort", "goal", "loop", "rename", "resume",
];

/// Options of several words that are said without the dash.
pub(super) const LONG_OPTIONS: &[&[&str]] = &[
    &["all", "features"],
    &["all", "targets"],
    &["dangerously", "skip", "permissions"],
    &["dry", "run"],
    &["force", "recreate"],
    &["force", "with", "lease"],
    &["frozen", "lockfile"],
    &["ignore", "case"],
    &["legacy", "peer", "deps"],
    &["log", "level"],
    &["name", "only"],
    &["name", "status"],
    &["no", "cache"],
    &["no", "edit"],
    &["no", "verify"],
    &["remove", "orphans"],
    &["save", "dev"],
    &["save", "exact"],
    &["set", "upstream"],
    &["show", "current"],
];

/// Words before an option in a sentence that names no program: "run it with dash dash verbose".
pub(super) const BEFORE_AN_OPTION: &[&str] = &[
    "a", "add", "and", "called", "does", "drop", "flag", "is", "option", "or", "pass", "passing",
    "remove", "set", "the", "try", "use", "using", "via", "with", "without",
];

/// Short options said as one word.
pub(super) const OPTION_GROUPS: &[&str] = &[
    "al", "am", "avz", "czf", "eo", "fd", "fdx", "it", "la", "lah", "ld", "lh", "lt", "ne", "np",
    "rf", "ri", "rn", "sf", "tulpn", "ul", "vv", "xe", "xzf", "xvf", "zxvf",
];

/// Words that are never part of a name in code: they join or start clauses.
pub(super) const JOINING: &[&str] = &[
    "a", "about", "after", "also", "although", "am", "an", "and", "any", "are", "as", "at", "be",
    "because", "been", "before", "being", "between", "but", "by", "can", "could", "did", "do",
    "does", "during", "each", "every", "for", "from", "had", "has", "have", "he", "her", "here",
    "hers", "his", "how", "i", "i'm", "if", "in", "instead", "into", "is", "isn't", "it", "it's",
    "its", "just", "like", "may", "maybe", "me", "might", "mine", "must", "my", "not", "of", "off",
    "on", "onto", "or", "our", "ours", "over", "perhaps", "please", "she", "should", "since", "so",
    "some", "than", "that", "that's", "the", "their", "them", "then", "there", "these", "they",
    "this", "those", "though", "through", "to", "too", "under", "until", "up", "us", "very", "via",
    "was", "we", "were", "what", "when", "where", "whether", "which", "while", "who", "why",
    "will", "with", "without", "would", "yet", "you", "your",
];

/// Words before "slash" or "dot" that say what comes and are no part of it: "open dot env",
/// "the route slash users". A path starts at the symbol after them.
pub(super) const LEADING: &[&str] = &[
    "accept", "add", "all", "allow", "another", "attach", "call", "called", "cat", "cd", "change",
    "check", "convert", "copy", "create", "delete", "deleted", "do", "download", "edit",
    "endpoint", "enter", "export", "file", "find", "folder", "get", "hit", "hits", "ignore",
    "import", "inside", "list", "load", "ls", "made", "make", "missing", "move", "named", "need",
    "new", "no", "only", "open", "page", "parse", "patch", "path", "post", "print", "put", "read",
    "redirect", "remove", "rename", "route", "run", "save", "say", "see", "send", "start",
    "support", "supports", "try", "two", "type", "update", "upload", "url", "use", "used", "using",
    "visit", "write", "wrote",
];

/// Words before "to" after which "slash" starts an address: "it goes to slash home". "Going to
/// slash prices" has the verb.
pub(super) const GOES: &[&str] = &[
    "back",
    "go",
    "goes",
    "navigate",
    "navigates",
    "redirected",
    "redirects",
    "went",
];

/// Words before "slash" that an address follows: "redirect slash home".
pub(super) const VISITS: &[&str] = &[
    "at", "delete", "endpoint", "get", "hit", "hits", "open", "patch", "path", "post", "put",
    "redirect", "route", "to", "under", "url", "visit",
];

/// Words beside "slash" or "underscore" that speak of the sign itself: "a letter, underscore or
/// digit".
pub(super) const OF_THE_SIGN: &[&str] = &[
    "character",
    "characters",
    "command",
    "commands",
    "digit",
    "digits",
    "key",
    "keys",
    "letter",
    "letters",
    "mark",
    "marks",
    "menu",
    "missing",
    "sign",
    "signs",
    "symbol",
    "symbols",
];

/// Endings whose files are often named with a capital: "Button.tsx", "Budget.pdf".
pub(super) const CAPITAL_ENDINGS: &[&str] = &[
    "cs", "csv", "doc", "docx", "java", "jpg", "jsx", "kt", "md", "mov", "mp4", "pages", "pdf",
    "png", "ppt", "pptx", "svelte", "swift", "tsx", "txt", "vue", "xls", "xlsx", "zip",
];

/// Folders that have a capital.
pub(super) const CAPITAL_FOLDERS: &[&str] = &[
    "applications",
    "desktop",
    "documents",
    "downloads",
    "library",
    "movies",
    "pictures",
    "sources",
    "users",
];

/// Words before "at" that are no mailbox: "look at example dot com".
pub(super) const NO_MAILBOX: &[&str] = &[
    "account",
    "arrive",
    "available",
    "back",
    "book",
    "booked",
    "buy",
    "call",
    "check",
    "chat",
    "everybody",
    "everyone",
    "everything",
    "find",
    "folks",
    "form",
    "found",
    "going",
    "here",
    "home",
    "interview",
    "is",
    "job",
    "link",
    "listed",
    "live",
    "look",
    "looked",
    "looking",
    "meet",
    "meeting",
    "met",
    "more",
    "online",
    "order",
    "out",
    "page",
    "people",
    "post",
    "read",
    "register",
    "shop",
    "sign",
    "site",
    "someone",
    "start",
    "started",
    "stay",
    "stuff",
    "talk",
    "team",
    "there",
    "things",
    "today",
    "tomorrow",
    "up",
    "website",
    "work",
    "worked",
    "working",
];

/// Words before "slash" that make it the verb: "this will slash costs".
pub(super) const BEFORE_A_VERB: &[&str] = &[
    "can", "can't", "could", "did", "didn't", "do", "does", "don't", "he", "i", "it", "might",
    "must", "she", "should", "they", "we", "will", "won't", "would", "you",
];

/// Words of a sentence about a program, not of its command line.
pub(super) const TELLING: &[&str] = &[
    "again",
    "better",
    "breaks",
    "broke",
    "broken",
    "crashed",
    "crashes",
    "error",
    "errors",
    "everything",
    "failed",
    "failing",
    "fails",
    "first",
    "gave",
    "gives",
    "good",
    "great",
    "hangs",
    "looks",
    "needs",
    "never",
    "nothing",
    "now",
    "said",
    "says",
    "shows",
    "slow",
    "still",
    "stopped",
    "stuck",
    "takes",
    "today",
    "tomorrow",
    "tonight",
    "took",
    "tried",
    "unless",
    "worked",
    "working",
    "works",
];

/// What comes after "camel case" when the writing itself is meant.
pub(super) const NAMING: &[&str] = &[
    "better",
    "column",
    "columns",
    "convention",
    "conventions",
    "everywhere",
    "field",
    "fields",
    "file",
    "filenames",
    "files",
    "format",
    "functions",
    "identifiers",
    "keys",
    "name",
    "names",
    "naming",
    "only",
    "properties",
    "rule",
    "style",
    "throughout",
    "variable",
    "variables",
    "version",
    "versions",
];

/// What a function's name starts with.
pub(super) const FUNCTION_STARTS: &[&str] = &[
    "add",
    "build",
    "calculate",
    "check",
    "compute",
    "convert",
    "create",
    "delete",
    "fetch",
    "find",
    "format",
    "generate",
    "get",
    "handle",
    "has",
    "is",
    "load",
    "make",
    "merge",
    "parse",
    "read",
    "remove",
    "render",
    "reset",
    "save",
    "send",
    "set",
    "sort",
    "sync",
    "toggle",
    "update",
    "use",
    "validate",
    "write",
];

/// Commands of one word that are English words too. Said alone into a terminal they are typed.
pub(super) const ALONE: &[&str] = &["clear", "exit", "history", "logout"];

pub(super) const NODE_PROGRAMS: &[&str] = &["bun", "bunx", "npm", "npx", "pnpm", "yarn"];

/// Options that these programs have with a capital, which nobody says.
pub(super) const CAPITAL_OPTIONS: &[(&[&str], &str)] = &[
    (NODE_PROGRAMS, "-d"),
    (&["chmod", "chown"], "-r"),
    (&["curl"], "-x"),
];

/// What follows a command of git, and shows that "get" was "git": "get push origin main".
pub(super) const GIT_NAMES: &[&str] = &[
    "develop", "head", "main", "master", "origin", "pop", "upstream",
];

/// Words by which speakers take back what they said, which no command has.
pub(super) const TAKING_BACK: &[&str] =
    &["actually", "no", "nope", "oops", "scratch", "sorry", "wait"];

/// A program, the words that may follow it, and how many plain words come after those.
/// `MANY` is any number.
pub(super) struct Program {
    pub name: &'static str,
    pub commands: &'static [(&'static str, usize)],
    /// The plain words that may follow a program without a command word.
    pub words: usize,
    /// The name is an English word, or an everyday product, and needs an option or a path beside
    /// it when no command word of its own follows.
    pub word: bool,
}

pub(super) const MANY: usize = 5;

/// Programs one asks for in words too, with a path: "kill local host three thousand".
pub(super) const ONLY_WITH_AN_OPTION: &[&str] =
    &["claude", "codex", "echo", "kill", "open", "ping"];

const fn with_commands(name: &'static str, commands: &'static [(&'static str, usize)]) -> Program {
    Program {
        name,
        commands,
        words: 0,
        word: true,
    }
}

const fn plain(name: &'static str, words: usize) -> Program {
    Program {
        name,
        commands: &[],
        words,
        word: false,
    }
}

const fn an_english_word(name: &'static str, words: usize) -> Program {
    Program {
        name,
        commands: &[],
        words,
        word: true,
    }
}

const NODE: &[(&str, usize)] = &[
    ("add", MANY),
    ("audit", 1),
    ("build", 0),
    ("ci", 0),
    ("create", 2),
    ("dev", 0),
    ("dlx", 2),
    ("exec", 2),
    ("i", MANY),
    ("init", 1),
    ("install", MANY),
    ("link", 1),
    ("lint", 0),
    ("login", 0),
    ("outdated", 0),
    ("publish", 0),
    ("remove", MANY),
    ("run", 1),
    ("start", 0),
    ("test", 0),
    ("typecheck", 0),
    ("uninstall", MANY),
    ("update", MANY),
    ("upgrade", MANY),
    ("view", 1),
    ("why", 1),
    ("x", 2),
];

pub(super) const PROGRAMS: &[Program] = &[
    with_commands(
        "brew",
        &[
            ("cleanup", 0),
            ("doctor", 0),
            ("info", 1),
            ("install", MANY),
            ("list", 0),
            ("search", 1),
            ("services", 2),
            ("tap", 1),
            ("uninstall", MANY),
            ("update", 0),
            ("upgrade", MANY),
        ],
    ),
    with_commands("bun", NODE),
    with_commands("bunx", &[]),
    with_commands(
        "cargo",
        &[
            ("add", MANY),
            ("bench", 0),
            ("build", 0),
            ("check", 0),
            ("clean", 0),
            ("clippy", 0),
            ("doc", 0),
            ("fix", 0),
            ("fmt", 0),
            ("init", 0),
            ("install", 1),
            ("new", 1),
            ("publish", 0),
            ("run", 0),
            ("test", 1),
            ("tree", 0),
            ("update", 0),
        ],
    ),
    an_english_word("cat", 1),
    plain("cd", 1),
    plain("chmod", 2),
    plain("chown", 2),
    an_english_word("claude", 1),
    an_english_word("code", 1),
    an_english_word("codex", 1),
    plain("cp", 2),
    plain("curl", 1),
    with_commands(
        "docker",
        &[
            ("build", 0),
            ("compose", 2),
            ("exec", 3),
            ("images", 0),
            ("inspect", 1),
            ("kill", 1),
            ("login", 0),
            ("logs", 1),
            ("network", 2),
            ("ps", 0),
            ("pull", 1),
            ("push", 1),
            ("rm", 1),
            ("rmi", 1),
            ("run", 2),
            ("start", 1),
            ("stop", 1),
            ("system", 1),
            ("volume", 2),
        ],
    ),
    an_english_word("echo", MANY),
    with_commands(
        "gh",
        &[
            ("auth", 1),
            ("issue", 2),
            ("pr", 2),
            ("release", 2),
            ("repo", 2),
            ("run", 2),
            ("workflow", 2),
        ],
    ),
    with_commands(
        "git",
        &[
            ("add", MANY),
            ("bisect", 1),
            ("blame", 1),
            ("branch", 1),
            ("checkout", 2),
            ("cherry-pick", 1),
            ("clean", 0),
            ("clone", 1),
            ("commit", 0),
            ("config", 2),
            ("diff", 2),
            ("fetch", 2),
            ("init", 0),
            ("log", 1),
            ("merge", 1),
            ("mv", 2),
            ("pull", 2),
            ("push", 2),
            ("rebase", 1),
            ("reflog", 0),
            ("remote", 2),
            ("reset", 1),
            ("restore", 1),
            ("revert", 1),
            ("rm", 1),
            ("show", 1),
            ("stash", 1),
            ("status", 0),
            ("switch", 1),
            ("tag", 1),
            ("worktree", 2),
        ],
    ),
    with_commands(
        "go",
        &[
            ("build", 0),
            ("fmt", 0),
            ("generate", 0),
            ("mod", 1),
            ("run", 0),
            ("test", 0),
            ("vet", 0),
        ],
    ),
    plain("grep", 2),
    an_english_word("export", 1),
    an_english_word("head", 1),
    plain("htop", 0),
    an_english_word("java", 1),
    an_english_word("kill", 1),
    plain("killall", 1),
    with_commands(
        "kubectl",
        &[
            ("apply", 0),
            ("config", 2),
            ("delete", 2),
            ("describe", 2),
            ("exec", 2),
            ("get", 2),
            ("logs", 1),
            ("rollout", 2),
            ("scale", 1),
            ("top", 1),
        ],
    ),
    an_english_word("less", 1),
    plain("ls", 1),
    an_english_word("open", 1),
    an_english_word("source", 1),
    with_commands(
        "make",
        &[
            ("all", 0),
            ("build", 0),
            ("check", 0),
            ("clean", 0),
            ("deploy", 0),
            ("dev", 0),
            ("docs", 0),
            ("fmt", 0),
            ("format", 0),
            ("install", 0),
            ("lint", 0),
            ("release", 0),
            ("run", 0),
            ("setup", 0),
            ("test", 0),
        ],
    ),
    plain("mkdir", MANY),
    plain("mv", 2),
    an_english_word("nano", 1),
    an_english_word("node", 1),
    with_commands("npm", NODE),
    plain("npx", 3),
    plain("nvim", 1),
    an_english_word("ping", 1),
    with_commands(
        "pip",
        &[
            ("freeze", 0),
            ("install", MANY),
            ("list", 0),
            ("show", 1),
            ("uninstall", MANY),
        ],
    ),
    plain("pkill", 1),
    with_commands("pnpm", NODE),
    // "PS thanks" is no command.
    Program {
        name: "ps",
        commands: &[("aux", 0), ("ef", 0)],
        words: 0,
        word: false,
    },
    plain("psql", 1),
    plain("pwd", 0),
    plain("pytest", 0),
    an_english_word("python", 1),
    an_english_word("python3", 1),
    plain("rg", 2),
    plain("rm", MANY),
    plain("rmdir", 1),
    plain("rsync", 2),
    plain("scp", 2),
    plain("ssh", 1),
    with_commands(
        "supabase",
        &[
            ("db", 2),
            ("functions", 2),
            ("init", 0),
            ("link", 0),
            ("login", 0),
            ("start", 0),
            ("status", 0),
            ("stop", 0),
        ],
    ),
    with_commands(
        "swift",
        &[("build", 0), ("package", 1), ("run", 0), ("test", 0)],
    ),
    an_english_word("tail", 1),
    an_english_word("tar", 1),
    with_commands(
        "terraform",
        &[("apply", 0), ("destroy", 0), ("init", 0), ("plan", 0)],
    ),
    an_english_word("touch", MANY),
    plain("tsc", 0),
    plain("unzip", 1),
    with_commands(
        "vercel",
        &[
            ("deploy", 0),
            ("env", 1),
            ("link", 0),
            ("login", 0),
            ("logs", 0),
        ],
    ),
    plain("vim", 1),
    plain("vitest", 1),
    plain("wc", 1),
    plain("wget", 1),
    plain("whoami", 0),
    with_commands(
        "wrangler",
        &[("deploy", 0), ("dev", 0), ("login", 0), ("tail", 0)],
    ),
    an_english_word("xcodebuild", 1),
    with_commands("yarn", NODE),
];
