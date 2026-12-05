# Feedlight

> **Because focus matters.**

**Read the web without the noise.** A private RSS reader for Mac with local AI and built-in voices.

![Feedlight demo: the timeline, key points, chat, highlights and the daily digest](website/public/feedlight-demo.gif)

**[Download for Mac](../../releases/latest)** · **[Website](https://www.feedlight.app)** · **[Docs](https://www.feedlight.app/docs/)**

---

## Why Feedlight

- **Private by design.** No account, no tracking, no cloud. Your feeds, articles and highlights stay in a database on your Mac.
- **AI that runs on your Mac.** Key points, article chat and Explain, powered by [Ollama](https://ollama.com) or any OpenAI-compatible local server. Prefer the cloud? Use Gemini with your own key.
- **Made for reading.** A calm reader, highlights and notes that sync to your Obsidian vault, and read aloud with your Mac's built-in voices.

---

## Install

1. Download the DMG from the [latest release](../../releases/latest).
2. Open it and drag **Feedlight** to Applications.

Or install it with [Homebrew](https://brew.sh):

```bash
brew tap nishanshetty/feedlight
brew trust nishanshetty/feedlight   # recent Homebrew versions ask you to trust taps once
brew install --cask feedlight
```

Feedlight is signed and notarized by Apple, and runs on **macOS 13.3 Ventura or later**, on both Apple silicon and Intel Macs. New versions install from inside the app; see [Updates](#updates).

---

## Features

**Reading**
- **Timeline:** magazine-style cards or a compact list, grouped by day, with full-text search (`/`). Unread articles stand out with a bold title.
- **Reader:** a distraction-free reading pane powered by Mozilla Readability (the engine behind Firefox Reader View), with three fonts, adjustable size, width and line spacing, and light or dark to match your Mac.
- **Resume reading:** Feedlight remembers how far you got and picks up where you left off.
- **Read any URL or PDF:** press `⌘L` to open any article link or a local PDF in the reader.
- **Highlights and notes:** select text to highlight it or add a note; copy them as Markdown.
- **Obsidian sync:** choose a vault folder and every saved or highlighted article becomes a note there (frontmatter, key points, highlights) that stays up to date. Your own writing in the note is never touched.

**AI** (optional, off by default)
- **Key points:** click ✦ for the article's main points, as many as it needs. They're saved, so reopening the article shows them again.
- **Chat:** ask questions about the article, with suggested questions to get started.
- **Explain / Ask:** select any passage and get an explanation, or quote it into a question.
- **Daily digest:** a short summary of everything published in the last 24 hours.
- **Weekly newsletter:** while reading, add articles to this week's issue with a one-line comment; then order them, feature one, add an intro (or let AI draft it from your comments) and copy the issue as rich text or Markdown to share. Past issues are kept.
- **Discover:** search ideas based on your subscriptions, to find new feeds.

Runs on [Ollama](https://ollama.com) or any OpenAI-compatible server (llama.cpp, LM Studio, vLLM), fully on your machine, or on [Gemini](https://aistudio.google.com/apikey) with your own key.

**Listening**
- **Read aloud** with your Mac's built-in voices, including the Premium and Enhanced ones you can download for free. Each article is read in its own language, and the current paragraph is highlighted as it plays.
- **Controls:** `p` to play or pause, the media keys and AirPods, speeds from 0.75× to 2×, and click any paragraph to jump there.
- **Cloud voices:** Google Cloud or ElevenLabs, with your own key.

**Organising**
- **RSS and Atom:** paste a site's address and Feedlight finds its feed.
- **YouTube channels as feeds**, by URL or `@handle`.
- **Folders, tags and a Saved list**, plus Today and per-feed views.
- **OPML import and export** to move from Feedly, Inoreader or any other reader.
- **Feed analytics** to find noisy, ignored and dead feeds.
- **Background refresh** every hour by default, once a day at a time you pick, or on your own schedule — plus a check whenever the app opens.
- **Notifications:** unread count on the Dock icon, and an optional summary notification when new articles arrive while Feedlight is in the background.

**Privacy**
- No telemetry. Apart from fetching your feeds and the services you set up yourself (AI, cloud voices, YouTube), the only request Feedlight makes on its own is a once-a-day update check to GitHub, which you can turn off.
- API keys are stored in the macOS keychain, never in a settings file.
- AI assistants can read your library only if you turn it on (Settings → Integrations). What they read goes to the model they use.

### Keyboard shortcuts

| Key | Action |
|-----|--------|
| `j` / `k` | Next / previous item |
| `o` / `Enter` | Open the article |
| `m` | Toggle read / unread |
| `s` | Toggle saved |
| `Shift+A` | Mark all visible items as read |
| `/` | Search |
| `p` | Play / pause read aloud |
| `⌘L` | Read any URL or PDF |
| `Esc` | Close the article |
| `?` | Show all shortcuts |

### Screenshots

![The reader with key points and article chat](website/public/screenshots/summary.webp)

![Selecting text to explain, ask, listen, highlight or add a note](website/public/screenshots/highlights.webp)

---

## Updates

Feedlight checks for a new version at most once a day and offers to install it in one click. Every update is verified against the project's signing key before it's installed. You can turn the check off, or check right away, in **Settings → Updates**.

---

## Configuring API keys

Everything works without keys. Open **Settings** (at the bottom of the sidebar) to add optional services:

| Setting | Where to get it | Used for |
|---------|-----------------|----------|
| **YouTube Data API key** | [Google Cloud Console](https://console.cloud.google.com/) → APIs & Services → YouTube Data API v3 | Subscribing to YouTube channels by `@handle` |
| **Google Cloud TTS API key** | [Google Cloud Console](https://console.cloud.google.com/) → enable the Cloud Text-to-Speech API → Credentials → API key | Read aloud with Google's voices |
| **ElevenLabs API key** | [elevenlabs.io](https://elevenlabs.io) → profile → API keys | Read aloud with ElevenLabs voices |
| **Local API URL** | [ollama.com](https://ollama.com) (`ollama pull llama3.2`), or any OpenAI-compatible server: llama.cpp, vLLM, LM Studio | AI features, run locally. Ollama needs no key; an OpenAI-compatible server usually wants a bearer key |
| **Gemini API key** | [aistudio.google.com/apikey](https://aistudio.google.com/apikey) | AI features, run in the cloud |

Preferences live in the app data directory via `tauri-plugin-store`; API keys live in the macOS keychain, never in the plaintext store. Each key is sent only to the service it belongs to, over HTTPS. Choosing Gemini, Google or ElevenLabs sends **article text** to that service; every other feature, including the Local AI provider and the Mac's built-in voices, keeps article content on your machine.

### Read-aloud voices

The built-in Mac voices need no setup. For the best quality, download a **Premium** or **Enhanced** voice (for example *Ava (Premium)* or *Evan (Enhanced)*) in macOS **System Settings → Accessibility → Spoken Content → System Voice → Manage Voices**, restart Feedlight, and pick it in **Settings → Read Aloud**, where **Preview** lets you hear it first. Siri voices can't be used by other apps.

### AI setup

Pick one provider in Settings → **AI**. Local is the default and keeps article text
on your machine; Gemini is faster and needs no local model, but sends article text to
Google under your own key.

**Local — Ollama**

1. Install [Ollama](https://ollama.com) and pull a model: `ollama pull llama3.2`
2. Open Feedlight → Settings → **AI**, toggle it on, choose **Local**
3. Confirm the Local API URL (`http://localhost:11434`) — the model field fills itself from
   whatever your instance has installed; pick one or type a name
4. Hit **Test**

**Local — OpenAI-compatible server**

1. Run any server that speaks `/v1/models` and `/v1/chat/completions` — llama.cpp's
   `llama-server` on port 8080, vLLM, LM Studio's local server
2. Settings → **AI** → **Local**, set the protocol to **OpenAI-compatible**
3. Set the Local API URL (`http://192.168.1.10:8080` — `/v1` is added when the URL has no path), save the
   bearer key under **API key**, then pick a model from the list

The **API key** field only appears for the OpenAI-compatible protocol. Ollama's own API has
no notion of one, so the Ollama protocol never sends an `Authorization` header — a key you
saved for the other protocol stays in the keychain, unused, until you switch back.

**Gemini**

1. Create a key at [aistudio.google.com/apikey](https://aistudio.google.com/apikey)
2. Open Feedlight → Settings → **AI**, toggle it on, choose **Gemini**
3. Paste the key, **Save**, then hit **Test**

Either way, open any article and click ✦ in the reader header to get its key points.

### Use Feedlight from AI assistants (MCP)

Feedlight includes a read-only [MCP](https://modelcontextprotocol.io) server, so Claude
Desktop, Claude Code and other MCP assistants can search your feeds, articles, highlights
and notes. Ask things like *"what did I read about Postgres indexing this month?"* or
*"draft a newsletter from this week's starred articles."*

1. Settings → **Integrations** → turn on **Let AI Assistants Read Your Library** and confirm
2. Copy the snippet for your assistant:
   - **Claude Code:** run `claude mcp add --scope user feedlight -- /Applications/Feedlight.app/Contents/MacOS/feedlight-mcp`
   - **Claude Desktop:** add the server from the JSON in Settings to the `mcpServers` block of `~/Library/Application Support/Claude/claude_desktop_config.json` (create the file if it doesn't exist), then quit and reopen Claude Desktop

The server can't change anything, works while Feedlight is closed, and stops answering
as soon as you turn the switch off. Only articles from your feeds are shared: pages and
PDFs you opened directly (⌘L) never are. Whatever the assistant reads is sent to the model it
uses, which for most assistants is a cloud service. Full text is only stored for articles
you saved or highlighted; for the rest the assistant sees what the feed provided.

---

## Build from source

### Prerequisites

| Tool | Version |
|------|---------|
| [Rust](https://rustup.rs) | 1.80+ (stable) |
| Node.js | 22.10+ |
| Xcode Command Line Tools | Any recent version |

### Steps

```bash
git clone https://github.com/nishanshetty/feedlight.git
cd feedlight
npm install
npm run dev:app          # development build with hot-reload, as "Feedlight Dev"
npm run tauri build      # production .dmg + .app
```

The dev build uses its own app ID, so its data stays separate from an installed Feedlight. The production build outputs to `src-tauri/target/release/bundle/`.

---

## Tech stack

| Layer | Technology |
|-------|-----------|
| Shell | [Tauri 2](https://tauri.app) (Rust) |
| Frontend | React 19 + TypeScript + Tailwind CSS 4 |
| Router | TanStack Router |
| Database | SQLite via `tauri-plugin-sql` + `sqlx` |
| Feed parsing | [`feed-rs`](https://crates.io/crates/feed-rs) |
| Article extraction | [`@mozilla/readability`](https://github.com/mozilla/readability) |
| HTTP | `reqwest` (Rust) |
| AI | [Ollama](https://ollama.com) or any OpenAI-compatible local server, or the Gemini REST API |
| Read aloud | macOS `say` for the built-in voices; Google Cloud TTS and ElevenLabs REST APIs |
| Secrets | macOS keychain via `security-framework` |
| Settings | `tauri-plugin-store` |

---

## Project structure

```
src/                  # React / TypeScript frontend
  components/         # UI components
  lib/                # db.ts, settings.ts, analytics.ts, hooks
  pages/              # TanStack Router pages
  types/              # TypeScript types
src-tauri/            # Rust / Tauri backend
  src/
    commands/         # fetch_feed, fetch_article_html, tts, ai/, resolve_youtube_handle
    crawler.rs        # background feed refresh loop
    lib.rs            # Tauri app setup
  crates/
    feedlight-mcp/    # read-only MCP server for AI assistants (bundled binary)
  migrations/         # SQLite schema
website/              # feedlight.app (Astro)
```

For a deeper dive — architecture, full DB schema, the Rust command/IPC surface, and
a feature → code map — see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Feedback

- **Questions, ideas and feedback:** [GitHub Discussions](../../discussions)
- **Found a bug?** [Open a bug report](../../issues/new?template=bug_report.md)

The same links are in the app under **Settings → Feedback and help**.

---

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for dev
setup and checks. When your pull request is ready, comment **`/ready`** on it:
it gets the `ready to review` label and a review request. Once it's approved
and every check passes, it's labelled `ready to merge` automatically.

---

## License

[MIT](LICENSE) © 2026 Nishan Shetty
