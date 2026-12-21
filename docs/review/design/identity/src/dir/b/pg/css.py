from common import *
def vars_block(sel, v, t):
    keep = [k for k in v if not k.startswith(("--font", "--fs", "--radius")) and k != "--shadow"]
    s = ";".join(f"{k}:{v[k]}" for k in keep)
    ts = ";".join(f"--t-{k}:{t[k]}" for k in ("background", "foreground", "cursor", "selectionBackground", "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"))
    return f"{sel}{{{s};{ts};--firm:{v['--tree-line']};--shadow-c:{v['--shadow']}}}"
STATE_VAR = {"waiting_permission": "permission", "waiting_plan": "permission", "waiting_answer": "permission", "waiting_you": "you", "error": "error", "working": "working", "with_subagents": "subagents", "idle": "idle", "ended": "ended"}
def css():
    o = []
    o.append('@font-face{font-family:"B Sans";src:url("fonts/instrument-sans-latin-wdth-normal.woff2") format("woff2");font-weight:400 700;font-stretch:75% 100%;font-display:swap}')
    o.append('@font-face{font-family:"B Term";src:url("fonts/HiveMono-Regular.woff2") format("woff2");font-weight:400;font-display:swap}')
    o.append('@font-face{font-family:"B Term";src:url("fonts/HiveMono-Bold.woff2") format("woff2");font-weight:700;font-display:swap}')
    o.append(vars_block('#b [data-mode="dark"]', DV, DT)); o.append(vars_block('#b [data-mode="light"]', LV, LT))
    for st, var in STATE_VAR.items():
        o.append(f'#b [data-state="{st}"]{{--sc:var(--state-{var})}}')
    o.append(r'''
#b .lamp,#b .lampc{color:var(--sc,var(--text-3))}
#b .lamp{flex:none;overflow:visible;display:block}
#b .lamp .lamp-arc{transform-origin:8px 8px;animation:b-spin 1.6s linear infinite}
@keyframes b-spin{to{transform:rotate(360deg)}}
@media (prefers-reduced-motion:reduce){#b .lamp .lamp-arc{animation:none}}
#b .bi{fill:none;flex:none;display:block;overflow:visible}
#b .bmark{flex:none;display:block}
#b .ph{flex:none;display:block}

/* the page's own pieces */
#b .rule-b{font:500 26px/1.25 "B Sans",var(--sans);font-stretch:90%;letter-spacing:-.01em;max-width:30ch;margin:26px 0 8px}
#b .rule-b em{font-style:normal;text-decoration:underline;text-decoration-color:#d99a00;text-decoration-thickness:3px;text-underline-offset:5px}
#b .b-top{margin:22px 0 6px;max-width:980px}
#b .glance{display:grid;grid-template-columns:minmax(0,1.1fr) minmax(0,1fr);gap:28px;align-items:start;margin:18px 0 8px}
#b .glance ul{margin:0;padding-left:1.1em}
#b .glance li{margin:0 0 8px}
@media (max-width:900px){#b .glance{grid-template-columns:1fr}}
#b .crops{display:flex;flex-wrap:wrap;gap:18px;align-items:flex-start;margin:14px 0}
#b .crops figure{margin:0}
#b .crops figcaption{font:600 12px/1.3 var(--sans);letter-spacing:.06em;text-transform:uppercase;color:var(--ink-3);margin:0 0 6px}
#b .crops img{display:block;border:1px solid var(--line);max-width:100%;height:auto}
#b details.tables{margin:14px 0}
#b details.tables>summary{cursor:pointer;font:600 14px/1.4 var(--sans);padding:8px 0}
#b .pal{display:grid;grid-template-columns:1fr 1fr;gap:24px}
@media (max-width:1100px){#b .pal{grid-template-columns:1fr}}
#b .pal h4{margin-top:18px}
#b .pal .swatches{grid-template-columns:repeat(auto-fill,minmax(104px,1fr))}
#b .muda{display:inline-block;font:600 11px/1 var(--mono);letter-spacing:.04em;padding:3px 6px;border:1px solid currentColor;border-radius:3px;margin-right:6px;white-space:nowrap;vertical-align:1px}
#b .cols{display:grid;grid-template-columns:1fr 1fr;gap:28px}
@media (max-width:1000px){#b .cols{grid-template-columns:1fr}}
#b .small{font-size:14px;color:var(--ink-2)}
#b table .pts{font-variant-numeric:tabular-nums;text-align:right;white-space:nowrap}

/* live specimens: the direction itself */
#b .spec{background:var(--bg);color:var(--text);font:13px/1.45 "B Sans",system-ui,sans-serif;font-stretch:90%;border:1px solid var(--border);-webkit-font-smoothing:antialiased;overflow:hidden}
#b .spec *{box-sizing:border-box}
#b .spec .mono,#b .spec kbd{font-family:"B Term",ui-monospace,monospace}
#b .spec .eyebrow{font:500 11.5px/1.3 "B Sans",system-ui,sans-serif;font-stretch:90%;color:var(--text-3);text-transform:none;letter-spacing:0}
#b .spec .pad{padding:16px}
#b .spec .panel{background:var(--panel)}
#b .spec .bar{background:var(--bar)}
#b .spec .hl{border-color:var(--border)}
#b .bench{display:grid;gap:1px;background:var(--border)}
#b .bench>*{background:var(--bg);min-width:0}
#b .bench.c2{grid-template-columns:1fr 1fr}
#b .bench.c3{grid-template-columns:repeat(3,1fr)}
@media (max-width:1000px){#b .bench.c2,#b .bench.c3{grid-template-columns:1fr}}
#b .cellcap{display:flex;justify-content:space-between;gap:12px;padding:8px 12px;border-bottom:1px solid var(--border-subtle);background:var(--panel)}

/* state cards */
#b .states9{display:grid;grid-template-columns:repeat(3,1fr);gap:1px;background:var(--border)}
@media (max-width:1100px){#b .states9{grid-template-columns:1fr 1fr}}
@media (max-width:720px){#b .states9{grid-template-columns:1fr}}
#b .st{background:var(--bg);padding:16px;display:grid;grid-template-columns:56px 1fr;gap:4px 14px;align-items:start}
#b .st .big{grid-row:span 4;display:grid;place-items:center;width:56px;height:56px;background:var(--panel);border:1px solid var(--border-subtle)}
#b .st h5{margin:0;font:600 14px/1.3 "B Sans";font-stretch:90%;color:var(--text)}
#b .st p{margin:0;font-size:12.5px;color:var(--text-2);max-width:none}
#b .st .sizes{display:flex;align-items:center;gap:10px;margin-top:6px;color:var(--text-3)}
#b .st .sizes .w{color:var(--sc);font:600 11.5px/1 "B Sans";font-stretch:90%}
#b .st .sizes .shape{font-size:11.5px;color:var(--text-3)}

/* tree */
#b .tree{background:var(--panel);padding:4px 0;width:264px;max-width:100%}
#b .trow{display:flex;align-items:center;gap:6px;color:var(--text-3);min-width:0}
#b .trow:hover{background:var(--hover)}
#b .trow[data-selected]{background:var(--selected);box-shadow:inset 1px 0 0 var(--text)}
#b .trow.project{height:26px;padding:0 6px}
#b .trow.project .label{font-weight:500;color:var(--text)}
#b .trow.worktree{height:24px;padding:0 8px 0 20px}
#b .trow.worktree .label{font:400 12.5px/1.4 "B Term";color:var(--text);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:0}
#b .trow .health{margin-left:auto;display:flex;gap:6px;font-size:12px;white-space:nowrap;font-variant-numeric:tabular-nums}
#b .trow .add{color:var(--diff-added)}#b .trow .del{color:var(--diff-removed)}
#b .trow.agent{padding:3px 8px 5px 40px;align-items:flex-start}
#b .trow.agent>.lamp{margin-top:2px}
#b .alines{display:flex;flex-direction:column;min-width:0;flex:1}
#b .alines .label{font-weight:500;color:var(--text);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#b .sline{display:flex;gap:5px;align-items:baseline;min-width:0;font-size:11.5px;line-height:15px;white-space:nowrap}
#b .sline .sl{flex:0 1 auto;min-width:0;overflow:hidden;text-overflow:ellipsis;color:var(--text-2)}
#b .sline .sl[data-need]{font-weight:600;color:var(--sc)}
#b .sline .sm{flex:1 1 0;min-width:0;overflow:hidden;text-overflow:ellipsis;color:var(--text-3)}
#b .sline .sx{flex:none;margin-left:auto;color:var(--text-3);font-variant-numeric:tabular-nums}
#b .subline{display:flex;align-items:center;gap:5px;height:18px;padding:0 8px 0 56px;font-size:11px;color:var(--text-3);white-space:nowrap}
#b .subline b{font-weight:400;color:var(--text-2)}
#b .subline .t{margin-left:auto;flex:none}
#b .subline span:not(.t){min-width:0;overflow:hidden;text-overflow:ellipsis}

/* title bar, pulse strip, tabs, status bar */
#b .tbar{height:34px;display:flex;align-items:center;background:var(--bar);border-bottom:1px solid var(--border);padding:0 10px 0 12px;gap:10px;min-width:0}
#b .tl{display:flex;gap:8px;margin-right:6px}#b .tl i{width:12px;height:12px;border-radius:50%;background:var(--text-4);opacity:.55}
#b .brand{display:flex;align-items:center;gap:8px;font-size:12px;font-weight:500;color:var(--text-2)}
#b .tspace{flex:1;display:flex;align-items:center;justify-content:center;gap:10px;min-width:0}
#b .pulse{display:flex;align-items:center}
#b .pcell{width:20px;height:20px;display:grid;place-items:center;border:0;border-radius:2px;background:transparent;padding:0;cursor:pointer;color:inherit}
#b .psep{width:1px;height:12px;margin:0 5px;background:var(--firm)}
#b .pcell:hover{background:var(--hover)}
#b .pcell:focus-visible{outline:2px solid var(--focus);outline-offset:1px;border-radius:0}
#b .pread{font-size:12px;color:var(--text-2);white-space:nowrap}
#b .bell{position:relative;width:32px;height:26px;display:grid;place-items:center;color:var(--text-3)}
#b .bell[data-pending]{color:var(--state-permission)}
#b .bell .n{position:absolute;top:1px;right:1px;min-width:14px;height:14px;padding:0 3px;border-radius:2px;background:var(--state-you);color:var(--on-accent);font:600 10px/14px "B Sans";text-align:center;box-shadow:0 0 0 2px var(--bar)}
#b .tabs{display:flex;height:34px;background:var(--panel);border-bottom:1px solid var(--border);min-width:0;overflow:hidden}
#b .tab{display:flex;align-items:center;gap:7px;padding:0 12px;border-right:1px solid var(--border);color:var(--text-2);white-space:nowrap;min-width:0}
#b .tab[data-active]{background:var(--bg);color:var(--text)}
#b .tab[data-state^="waiting_"],#b .tab[data-state="error"]{box-shadow:inset 0 2px 0 var(--sc)}
#b .tab .mono{font-size:12.5px}
#b .tab>span{overflow:hidden;text-overflow:ellipsis}
#b .sbar{height:24px;display:flex;align-items:center;gap:12px;padding:0 10px;background:var(--bar);border-top:1px solid var(--border);font-size:12px;color:var(--text-2);white-space:nowrap;font-variant-numeric:tabular-nums}
#b .sbar .sq{width:7px;height:7px;border-radius:50%;background:var(--text-3)}
#b .sbar .r{margin-left:auto;color:var(--text-3)}
#b .sbar .g{display:flex;align-items:center;gap:6px}

/* menu bar strips and the notification */
#b .mbs{display:grid;gap:10px}
#b .menubar .hx{display:flex;align-items:center;gap:14px}
#b .notif{display:grid;grid-template-columns:38px 1fr;gap:12px;align-items:center;max-width:360px;padding:12px 14px;border-radius:16px;font:13px/1.35 var(--sans)}
#b .notif.dark{background:#2b2b2f;color:#f4f4f6;box-shadow:0 8px 24px rgba(0,0,0,.35)}
#b .notif.light{background:#f6f6f6;color:#1b1b1f;box-shadow:0 8px 24px rgba(0,0,0,.14)}
#b .notif .app{width:38px;height:38px;border-radius:9px;background:#0f1012;color:#f2f3f5;display:grid;place-items:center}
#b .notif b{display:block}
#b .notif span{opacity:.75}

/* terminal and code */
#b .term{background:var(--t-background);color:var(--t-foreground);font:13px/1.35 "B Term",ui-monospace,monospace;padding:14px 16px;white-space:pre;overflow:auto;margin:0}
#b .term .dim{color:var(--t-brightBlack)}
#b .code{background:var(--bg);color:var(--syn-plain);font:13px/1.5 "B Term",ui-monospace,monospace;padding:14px 16px;white-space:pre;overflow:auto;margin:0}
#b .ansi{display:grid;grid-template-columns:repeat(8,1fr);gap:1px;background:var(--border)}
#b .ansi span{background:var(--t-background);padding:8px 6px;font:11px/1.3 "B Term",monospace;text-align:center}

/* type specimen */
#b .type{display:grid;grid-template-columns:1fr 1fr;gap:1px;background:var(--border)}
@media (max-width:1000px){#b .type{grid-template-columns:1fr}}
#b .type>div{background:var(--bg);padding:18px 20px;min-width:0}
#b .type .big{font:600 44px/1.05 "B Sans";font-stretch:90%;letter-spacing:-.02em;margin:10px 0 14px}
#b .type .bigm{font:400 30px/1.15 "B Term";margin:10px 0 14px}
#b .type .ln{display:flex;gap:14px;align-items:baseline;border-top:1px solid var(--border-subtle);padding:6px 0;white-space:nowrap;overflow:hidden}
#b .type .ln i{font:400 11px/1 "B Sans";font-stretch:90%;color:var(--text-3);width:104px;flex:none;font-style:normal}
#b .wd{display:grid;gap:6px;margin-top:10px}
#b .wd div{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}

/* icons */
#b .icons{display:grid;grid-template-columns:repeat(auto-fill,minmax(92px,1fr));gap:0;background:var(--bg)}
#b .icons>div{box-shadow:inset -1px -1px 0 var(--border);padding:14px 8px 10px;display:grid;justify-items:center;gap:8px;color:var(--text)}
#b .icons .row{display:flex;gap:10px;align-items:center;color:var(--text-2)}
#b .icons span{font-size:11px;color:var(--text-3)}
#b .shapes{display:flex;flex-wrap:wrap;gap:22px;align-items:flex-end}
#b .shapes>div{display:grid;gap:8px;justify-items:start;font-size:12px;color:var(--text-2)}

/* components */
#b .btn{height:26px;padding:0 12px;border:0;border-radius:2px;font:500 12px/1 "B Sans";font-stretch:90%;display:inline-flex;align-items:center;gap:8px;cursor:pointer;white-space:nowrap;transition:background 100ms linear}
#b .btn.primary{background:var(--accent);color:var(--on-accent);font-weight:600}
#b .btn.primary:hover{background:var(--accent-hover)}
#b .btn.secondary{background:transparent;color:var(--text);box-shadow:inset 0 0 0 1px var(--firm)}
#b .btn.secondary:hover{background:var(--hover)}
#b .btn.ghost{background:transparent;color:var(--text-2)}
#b .btn.ghost:hover{background:var(--hover);color:var(--text)}
#b .btn.danger{background:transparent;color:var(--state-error);box-shadow:inset 0 0 0 1px var(--state-error)}
#b .btn.danger:hover{background:color-mix(in srgb,var(--state-error) 14%,transparent)}
#b .btn.you{background:var(--state-permission);color:#111214;font-weight:600}
#b .btn:disabled{background:var(--accent-disabled);color:var(--text-3);cursor:default}
#b .btn:focus-visible,#b .btn.focus{outline:none;box-shadow:0 0 0 2px var(--bg),0 0 0 4px var(--focus)}
#b .btn.secondary.focus{box-shadow:inset 0 0 0 1px var(--firm),0 0 0 2px var(--bg),0 0 0 4px var(--focus)}
#b .spec kbd{font-size:10.5px;line-height:14px;padding:0 4px;border:1px solid var(--border);border-radius:2px;color:var(--text-3);background:transparent;box-shadow:none}
#b .btn.primary kbd{border-color:var(--on-accent-border);color:inherit}
#b .fld{display:grid;gap:6px}
#b .fld>span{font-size:12px;color:var(--text-2)}
#b .inp{height:28px;padding:0 10px;background:var(--bg);border:1px solid var(--border);border-radius:2px;color:var(--text);font:400 12.5px/1 "B Term";width:100%;outline:none}
#b .inp:focus,#b .inp.focus{border-color:var(--focus);box-shadow:0 0 0 1px var(--focus)}
#b .sel{height:28px;padding:0 8px 0 10px;background:var(--bg);border:1px solid var(--border);border-radius:2px;display:flex;align-items:center;justify-content:space-between;gap:8px;color:var(--text)}
#b .menu{background:var(--panel);border:1px solid var(--firm);border-radius:3px;box-shadow:0 2px 6px var(--shadow-c);padding:3px;min-width:200px;display:grid}
#b .menu .mi{height:26px;display:flex;align-items:center;gap:8px;padding:0 10px;color:var(--text)}
#b .menu .mi[data-active]{background:var(--hover);box-shadow:inset 1px 0 0 var(--text)}
#b .menu .mi kbd{margin-left:auto}
#b .menu .mi.danger{color:var(--state-error)}
#b .menu hr{border:0;border-top:1px solid var(--border-subtle);margin:3px 0;width:100%}
#b .dlg{background:var(--panel);border:1px solid var(--firm);border-radius:3px;box-shadow:0 6px 18px var(--shadow-c);max-width:420px}
#b .dlg header{height:40px;display:flex;align-items:center;justify-content:space-between;padding:0 12px 0 16px;border-bottom:1px solid var(--border);font-weight:600}
#b .dlg .body{padding:14px 16px;display:grid;gap:12px}
#b .dlg footer{display:flex;justify-content:flex-end;gap:8px;padding:12px 16px;border-top:1px solid var(--border-subtle)}
#b .toast{display:flex;align-items:center;gap:10px;background:var(--panel);border:1px solid var(--firm);border-radius:3px;box-shadow:0 2px 6px var(--shadow-toast);padding:8px 10px 8px 12px;max-width:340px}
#b .toast .x{margin-left:auto;color:var(--text-3)}
#b .tip{display:inline-flex;align-items:center;gap:8px;background:var(--text);color:var(--bg);border-radius:2px;padding:4px 8px;font-size:12px}
#b .tip kbd{border-color:color-mix(in srgb,var(--bg) 35%,transparent);color:inherit}
#b .chk{display:flex;align-items:center;gap:8px}
#b .chk i{width:14px;height:14px;border:1px solid var(--firm);border-radius:2px;display:grid;place-items:center;color:var(--on-accent)}
#b .chk i[data-on]{background:var(--accent);border-color:var(--accent)}
#b .swt{width:26px;height:14px;border:1px solid var(--firm);border-radius:7px;position:relative;flex:none}
#b .swt::after{content:"";position:absolute;top:2px;left:2px;width:8px;height:8px;border-radius:50%;background:var(--text-3)}
#b .swt[data-on]{background:var(--accent);border-color:var(--accent)}
#b .swt[data-on]::after{left:14px;background:var(--on-accent)}
#b .segc{display:inline-flex;border:1px solid var(--border);border-radius:2px;overflow:hidden}
#b .segc span{padding:4px 12px;font-size:12px;color:var(--text-2)}
#b .segc span[data-on]{background:var(--selected);color:var(--text)}
#b .empty{display:grid;gap:10px;justify-items:start;padding:26px 22px;color:var(--text-2)}
#b .empty h5{margin:0;font:600 15px/1.3 "B Sans";font-stretch:90%;color:var(--text)}
#b .empty p{margin:0;font-size:12.5px}
#b .lnk{color:var(--text);text-decoration:underline;text-underline-offset:2px}
#b .comp{display:grid;grid-template-columns:repeat(3,1fr);gap:1px;background:var(--border)}
@media (max-width:1100px){#b .comp{grid-template-columns:1fr 1fr}}
@media (max-width:720px){#b .comp{grid-template-columns:1fr}}
#b .comp>div{background:var(--bg);padding:16px;display:grid;gap:12px;align-content:start;min-width:0}
#b .comp .rowf{display:flex;flex-wrap:wrap;gap:10px;align-items:center}

/* motion: the only loop */
#b .loop{display:flex;flex-wrap:wrap;gap:18px;align-items:center;padding:16px}
''')
    return "\n".join(o)
if __name__ == "__main__":
    (ROOT / "css" / "dir-b.css").write_text(css()); print("css", len(css()))
