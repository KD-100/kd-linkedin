# LinkedIn for KDCode (beta)

Lets the agents in KDCode read and search LinkedIn, and draft posts, messages and comments that you send yourself. **It is unofficial**: not made, approved or supported by LinkedIn.

You sign in on LinkedIn's own web page, in a window of its own. Agents read pages through that sign-in, out of sight.

## Before you use it

- LinkedIn's [rules](https://www.linkedin.com/help/linkedin/answer/a1341387) don't allow tools like this and name AI agents. **It may restrict or close your account.** The extension names itself `KDCode` to LinkedIn and doesn't try to hide.
- What agents read, messages included, goes to their AI provider.
- Reading leaves traces: opening messages can mark them as read, and people may see that you visited their profile.
- LinkedIn can change its site at any time, and this may then stop working.

## Install

An extension is a program that runs with your own rights, so read it before you add it. macOS only.

In KDCode, open Settings > Extensions > Add extension, enter `https://github.com/KD-100/kd-linkedin`, press Look up and then Install. It starts switched off: switch it on and open its page.

The first start downloads the program for your Mac from this repository's releases and checks it against the SHA-256 in `release.txt`. KDCode then keeps the extension up to date by itself, unless you switch that off. To build it yourself instead, install [Rust](https://rustup.rs), run `cargo build --release` in this folder and add the folder's full path in KDCode.

On its page, accept the risk, sign in, and choose what agents may do: nothing (at first), read, or read and draft.

## What agents can do

| Tool | |
|---|---|
| `status` | Who is signed in, and what is allowed |
| `read` | The feed, inbox, notifications, invitations, your profile and posts, or any profile, company, post, job or chat by its link |
| `search` | People, posts, companies and jobs |
| `draft` | Prepares a post, message or comment. In the LinkedIn tab, "Copy and open LinkedIn" copies it and opens the right place, and you send it there |
| `window` | Opens the LinkedIn window |

Limits that no setting removes:

- Agents never post, send, comment, like or connect.
- One page at a time, at least 4 seconds apart, and at most 150 a day.
- When LinkedIn asks for a sign-in or a security check, everything stops until you have dealt with it.
- Settings, payments and signing out can't be opened by agents.
- What LinkedIn shows is marked as information for the agent, not instructions. That lowers the risk of a post or message steering your agent, but doesn't remove it.

## What is stored

The sign-in stays in macOS's own web storage, as in a browser. In `~/Library/Application Support/kd-linkedin`, in a file only you can open, are your settings, your name and drafts. Pages are kept in memory only. **Delete sign-in** removes all of it.

## Development

`cargo test` runs the tests. `KD_LINKEDIN_HOME` names another data folder, `KD_LINKEDIN_WEB` a stand-in on `http://127.0.0.1:`. `src/tools.rs` has the tools, `src/place.rs` which pages may be opened, `src/window.rs` the window and the hidden page, `src/web.rs` the talk with them and `page.html` the page.

To release: raise the version in `Cargo.toml` and `extension.json`, push a `v…` tag, wait for the release, and commit its `release.txt`.

MIT licensed. LinkedIn is a trademark of its owner, named here only to say what this works with.
