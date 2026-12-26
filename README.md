<h1 align="center">koli studio</h1>

<p align="center">
  <b>One desktop app for Claude Code, Codex and Antigravity, written in <a href="https://github.com/tempestrimuru0/koli/releases">koli</a>.</b><br>
  koli is a very fast language. I used it to build a whole app, to test how fast it really is.
</p>

<p align="center">
  <a href="https://github.com/tempestrimuru0/koli-studio/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/tempestrimuru0/koli-studio?style=for-the-badge&logo=github&logoColor=white&label=stars&labelColor=16161a&color=3d3d4a"></a>
  <a href="https://github.com/tempestrimuru0/koli-studio/forks"><img alt="Forks" src="https://img.shields.io/github/forks/tempestrimuru0/koli-studio?style=for-the-badge&logo=git&logoColor=white&label=forks&labelColor=16161a&color=3d3d4a"></a>
  <a href="https://github.com/tempestrimuru0/koli-studio/issues"><img alt="Issues" src="https://img.shields.io/github/issues/tempestrimuru0/koli-studio?style=for-the-badge&label=issues&labelColor=16161a&color=3d3d4a"></a>
  <a href="https://github.com/tempestrimuru0/koli-studio/commits"><img alt="Last commit" src="https://img.shields.io/github/last-commit/tempestrimuru0/koli-studio?style=for-the-badge&label=last%20commit&labelColor=16161a&color=3d3d4a"></a>
  <br>
  <a href="https://github.com/tempestrimuru0/koli-studio/releases/latest"><img alt="Downloads" src="https://img.shields.io/github/downloads/tempestrimuru0/koli-studio/total?style=for-the-badge&label=downloads&labelColor=16161a&color=3d3d4a"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/tempestrimuru0/koli-studio?style=for-the-badge&label=license&labelColor=16161a&color=3d3d4a"></a>
  <a href="#get-it"><img alt="Windows and Linux" src="https://img.shields.io/badge/runs%20on-windows%20%2B%20linux-3d3d4a?style=for-the-badge&labelColor=16161a"></a>
  <a href="https://github.com/tempestrimuru0/koli/releases"><img alt="Written in koli" src="https://img.shields.io/badge/written%20in-koli-2f6bff?style=for-the-badge&labelColor=16161a"></a>
</p>

<img src="docs/studio.webp" width="100%" alt="koli studio builds a timer from an empty folder: the agent thinks, the code appears live on the right, then the page opens in the built-in browser">

## Why

I wanted to know how fast koli really is. A loop that adds numbers says little, so I gave the language a real job: a complete desktop app that has to stay smooth while agents write code in it.

Layout, animations, editor, syntax colours, diffs, Markdown and the conversation with three different agents are all koli: **14,657 lines** of it. A Rust library opens the window and paints the pixels.

## How fast it is

|  | Quick engine | LLVM 23 |
|:--|--:|--:|
| Check the whole app for errors | **83 ms** | **83 ms** |
| Compile it to a native program | **1.2 s** | 20 s |
| From launch to the first frame | **30 ms** | **30 ms** |
| koli's work for one frame, median | 0.9 ms | **0.7 ms** |
| koli's work for one frame, 99 out of 100 | under 8.5 ms | under 8.5 ms |
| Colour the syntax of all 14,657 lines | 13 ms | **8 ms** |
| Diff two versions of those lines | **3.5 ms** | **3.5 ms** |
| Memory in use, agents not included | 30 MB | **27 MB** |
| Size of the program | 5.9 MB | **2.9 MB** |

At 60 frames per second there are 16.7 ms for each frame. koli usually needs less than one.
