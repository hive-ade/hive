from common import *
NEED = {"waiting_permission", "waiting_plan", "waiting_answer", "waiting_you", "error"}
def agent(state, title, label, meta, ctx, selected=False):
    need = " data-need" if state in NEED else ""
    return f'<div class="trow agent"{" data-selected" if selected else ""}>{lamp(state, 14)}<div class="alines"><span class="label">{title}</span><span class="sline" data-state="{state}"><span class="sl"{need}>{label}</span><span class="sm">{meta}</span><span class="sx">{ctx}</span></span></div></div>'
def sub(state, typ, act, t): return f'<div class="subline">{lamp(state, 11)}<b>{typ}</b><span>{act}</span><span class="t">{t}</span></div>'
def wt(name, health=""): return f'<div class="trow worktree">{ph("branch", 14)}<span class="label mono">{name}</span><span class="health">{health}</span></div>'
def proj(name): return f'<div class="trow project">{ph("folder", 14)}<span class="label">{name}</span></div>'
def tree():
    return "".join([
        proj("shop"),
        wt("main"), agent("with_subagents", "Split the cart reducer", "running subagents", "1m", "ctx 11%"), sub("working", "Explore", "Searching useSession", "42s"),
        wt("fix-login", '<span>↑3 ↓1</span><span class="add">+4</span><span class="del">−1</span>'), agent("waiting_permission", "Rate-limit the login endpoint", "waiting for permission", "3m", "ctx 23%"), agent("working", "Fix the login redirect on Safari", "working", "9m · Updating the test", "ctx 69%", True),
        wt("feat-checkout", '<span>↑1</span><span class="add">+48</span><span class="del">−2</span>'), agent("waiting_you", "Checkout: coupon field", "waiting for you", "4m", "ctx 34%"),
        proj("api"),
        wt("main", '<span class="add">+44</span><span class="del">−7</span>'), agent("waiting_plan", "Move the queue to Postgres", "waiting for plan approval", "1m", "ctx 46%"), agent("waiting_answer", "Add the audit log", "waiting for your answer", "12s", "ctx 57%"), agent("error", "Upgrade the ORM", "error", "API error 529", "ctx 91%"),
        wt("refactor-auth-session", '<span>merged</span>'), agent("idle", "Rename the session helpers", "idle", "11m", "ctx 80%"), agent("ended", "Remove the legacy token", "ended", "2h", ""),
    ])
ORDER = ["waiting_permission", "waiting_plan", "waiting_answer", "error", "waiting_you", "working", "with_subagents", "idle", "ended"]
def pulse(states):
    states = sorted(states, key=ORDER.index); need = sum(s in NEED for s in states)
    cells = []
    for i, s in enumerate(states):
        if need and i == need: cells.append('<span class="psep"></span>')
        cells.append(f'<button class="pcell" data-state="{s}" title="{s.replace("_", " ")}">{lamp(s, 12)}</button>')
    # the count is the bell's, once: the row reads it aloud only
    said = f'; {need} need{"s" if need == 1 else ""} you' if need else ""
    return f'<div class="pulse" role="group" aria-label="Agents, most urgent first{said}">{"".join(cells)}</div>'
def titlebar(states, bell=0):
    b = f'<span class="bell"{" data-pending" if bell else ""}>{ph("bell", 15)}{f"<span class=n>{bell}</span>" if bell else ""}</span>'
    return f'<div class="tbar"><span class="tl"><i></i><i></i><i></i></span><span class="brand">{mark(16)}Hive</span><div class="tspace">{pulse(states)}</div>{b}</div>'
def tabs(items):
    out = []
    for i, (st, name) in enumerate(items):
        if st: out.append(f'<div class="tab" data-state="{st}"{" data-active" if i == 1 else ""}>{lamp(st, 14)}<span>{name}</span></div>')
        else: out.append(f'<div class="tab">{ph("terminal", 14)}<span class="mono">{name}</span></div>')
    return f'<div class="tabs">{"".join(out)}</div>'
ALL8 = ["waiting_permission", "waiting_plan", "waiting_answer", "waiting_you", "with_subagents", "working", "working", "idle"]

def estados():
    cards = "".join(f'''<div class="st" data-state="{st}"><div class="big">{lamp(st, 32)}</div><h5>{pt}</h5><p>{desc}</p>
<div class="sizes">{lamp(st, 16)}{lamp(st, 14)}{lamp(st, 12)}<span class="w">{en}</span></div>
<div class="sizes"><span class="shape">{shape}</span></div></div>''' for st, var, pt, en, shape, desc in STATES)
    def tray(state, n=""):
        cnt = f'<span style="font:500 12px/1 var(--sans);margin-left:-9px">{n}</span>' if n else ""
        return f'<span class="mb-x" data-state="{state or ""}">{mark(16, mini_centre(state) if state else "")}</span>{cnt}'
    def menubar(mode, state, n, cap):
        return f'<div><div class="menubar {mode}" data-mode="{mode}"><span class="mb-left"><span>Hive</span><span>File</span><span>Edit</span><span>View</span></span>{tray(state, n)}<span class="mb-x"><svg viewBox="0 0 22 12" width="22" height="12" aria-hidden="true"><rect x=".75" y=".75" width="18" height="10.5" rx="3" fill="none" stroke="currentColor" stroke-width="1.2" opacity=".6"/><rect x="2.5" y="2.5" width="11" height="7" rx="1.5" fill="currentColor"/><rect x="20" y="4" width="1.6" height="4" rx=".8" fill="currentColor" opacity=".6"/></svg></span><span class="mb-clock">Dom 20 dez 21:14</span></div><p class="small" style="margin:4px 0 0">{cap}</p></div>'
    zoom = "".join(f'<div data-mode="{m}" style="display:grid;place-items:center;width:72px;height:72px;border-radius:10px;background:{bgc};color:{fg}" data-state="{s or ""}">{mark(48, mini_centre(s) if s else "", small=True)}</div>' for m, bgc, fg in [("light", "#e4e2ea", "#1b1b1f"), ("dark", "#24222c", "#f2f1f6")] for s in [None, "waiting_permission", "waiting_you", "error"])
    return f'''<h3>Estados dos agentes</h3>
<p>É aqui que a direção se apoia. Cada estado tem uma forma, uma cor e, num caso só, movimento. A forma segue a urgência: <b>losango</b> quando o agente está parado esperando uma decisão sua, <b>disco</b> quando é a sua vez, <b>quadrado</b> quando deu erro, <b>anel</b> quando ele segue sozinho, <b>círculo vazado</b> e <b>traço</b> quando não há nada a fazer. Forma cheia: precisa de você. Forma vazada: não precisa.</p>
<div class="toolbar"><span class="lbl">Ao vivo (HTML e SVG, não é imagem)</span>{seg("#b-states")}</div>
<div id="b-states" data-mode="dark">
<div class="spec"><div class="states9">{cards}</div></div>
<p class="small">Em cada cartão: o ícone a 32 px e depois a 16, 14 e 12 px (os tamanhos reais), e o texto como aparece no app.</p>
<h4>Os mesmos estados em cada lugar</h4>
<div class="spec bench" style="grid-template-columns:264px 1fr">
<div class="tree">{tree()}</div>
<div style="display:grid;align-content:start;gap:0">
<div class="cellcap"><span class="eyebrow">Barra de título: a fileira de estados (peça nova)</span><span class="eyebrow">8 agentes, 4 esperam</span></div>
{titlebar(ALL8, 3)}
<div class="cellcap"><span class="eyebrow">Abas: a linha de quem chama (peça nova)</span><span class="eyebrow">2 px, só em pedido ou erro</span></div>
{tabs([("waiting_permission", "Rate-limit the login endpoint"), ("working", "Fix the login redirect on Safari"), ("waiting_you", "Checkout: coupon field"), (None, "zsh"), ("idle", "Rename the session helpers")])}
<div class="cellcap"><span class="eyebrow">Quando ninguém espera por você</span><span class="eyebrow">sem traço separador</span></div>
{titlebar(["working", "working", "with_subagents", "idle", "ended"], 0)}
<div class="pad" style="font-size:12.5px;color:var(--text-2);display:grid;gap:8px;max-width:72ch">
<div><b style="color:var(--text)">A fileira, o sino e o F8.</b> A fileira mostra o <i>agora</i>: um ícone por agente do espaço, o mais urgente à esquerda, na mesma ordem do F8. Antes do traço, os que esperam por você. Clicar num ícone leva ao agente. O sino não muda: é a caixa de entrada, com o selo do que você ainda não viu e o histórico. O F8 não muda: vai ao primeiro da fileira. <b style="color:var(--text)">O número aparece uma vez só, no sino.</b> A versão anterior escrevia “2 need you” ao lado da fileira, e o selo do sino dizia o mesmo: o texto saiu. Quem usa leitor de tela ainda ouve a contagem.</div>
<div><b style="color:var(--text)">A linha na aba.</b> Na versão anterior toda aba de agente tinha uma linha na cor do estado, e a aba ativa ficava com uma linha azul de “trabalhando”. Linha em cima de aba costuma querer dizer “aba ativa”, e era isso que se lia. Agora a linha tem um sentido só: <i>este agente chama você</i> (âmbar ou laranja) ou <i>falhou</i> (vermelho). A aba ativa é a que tem a cor do painel, sem linha. Quem trabalha, espera sem pressa ou terminou aparece só no ícone da aba.</div>
<div><b style="color:var(--text)">Muitos agentes.</b> Os que esperam por você nunca somem. Se não couber (janela estreita, mais de 16 agentes), os outros se juntam por estado, com um número ao lado.</div>
<div><b style="color:var(--text)">Barra de status.</b> Não ganha nada: a fileira já mostra os estados.</div>
</div>
</div></div>
</div>
<h4>Fora da janela: barra de menus e notificação</h4>
<div class="cols"><div class="mbs">
{menubar("light", None, "", "Ninguém espera: a marca sozinha, na cor do sistema (imagem modelo, como hoje).")}
{menubar("light", "waiting_permission", "2", "Dois agentes esperam uma decisão: o losango âmbar no centro da marca.")}
{menubar("dark", "waiting_you", "1", "É a sua vez: disco laranja.")}
{menubar("dark", "error", "1", "Erro: quadrado vermelho.")}
</div><div>
<div style="display:flex;flex-wrap:wrap;gap:8px">{zoom}</div>
<p class="small" style="margin-top:10px">O mesmo ícone ampliado 3×. A marca é o <b>Anel</b> (opção A da seção Logo, escolha provisória). Hoje o ícone inteiro só muda de cor; aqui a marca fica parada e o centro mostra a forma e a cor do estado mais urgente. A 16 px numa tela comum o centro tem 6 px: as três formas se distinguem em tela Retina; fora dela, quem ajuda é a cor e o número.</p>
<p class="small">A 16 px o Anel usa um traço mais fino que o da folha de logos: com o traço original, as seis paredes se fecham num círculo. Esta direção foi desenhada primeiro com o H-sinal, que continua como alternativa na folha de logos.</p>
<div class="notif dark" style="margin-top:14px"><span class="app">{mark(24)}</span><div><b>Rate-limit the login endpoint</b><span>Waiting for permission · fix-login · shop</span></div></div>
<p class="small" style="margin-top:8px">Notificação do macOS (desenho estático: quem desenha o cartão é o sistema). O texto começa pelo título que o agente deu e diz o estado em palavras.</p>
</div></div>'''

def forma():
    core = ["worktree", "branch", "terminal", "diff", "files", "folder", "panel-left", "panel-right", "bell", "settings", "play", "search"]
    names = {"worktree": "worktree", "branch": "branch", "terminal": "terminal", "diff": "diff", "files": "arquivo", "folder": "projeto", "panel-left": "painel esq.", "panel-right": "painel dir.", "bell": "sino", "settings": "ajustes", "play": "rodar", "search": "buscar"}
    ic = "".join(f'<div>{icon(k, 32)}<div class="row">{icon(k, 16)}{icon(k, 14)}</div><span>{names[k]}</span></div>' for k in core)
    return f'''<h3>Forma e ícones</h3>
<div class="cols"><div>
<p><b>Cantos.</b> Painéis sem arredondamento. Controles (botão, campo, aba) com 2 px. O que flutua (menu, diálogo, aviso) com 3 px.</p>
<p><b>Bordas no lugar de sombras.</b> Linhas de 1 px em dois tons. O que flutua tem uma borda um pouco mais clara e uma sombra curta; fora disso não há sombra.</p>
<p><b>Densidade.</b> Igual à de hoje: as alturas de linha, de barra e de campo não mudam.</p>
<p><b>Ícones.</b> Continuam os do Phosphor, peso regular, como manda a decisão #54. Os únicos desenhados para o Hive são os nove ícones de estado, porque é neles que a direção se apoia.</p>
</div><div>
<div data-mode="dark" class="spec pad" id="b-shape"><div class="shapes">
<div><div style="width:120px;height:64px;background:var(--panel);border:1px solid var(--border)"></div>painel: 0 px</div>
<div><span class="btn secondary">Cancel</span>controle: 2 px</div>
<div><div class="menu" style="min-width:120px"><div class="mi" data-active>Rename…</div><div class="mi">Copy path</div></div>o que flutua: 3 px, borda e sombra curta</div>
</div></div>
<div class="toolbar">{seg("#b-shape")}</div>
</div></div>
<details class="tables"><summary>Estudo que ficou de fora: 12 ícones próprios</summary>
<p class="small">Desenhei 12 ícones num traço reto de 1,5 px para comparar com o Phosphor. Não recomendo trocar agora: o ganho é pequeno, o custo é de ≈ 4 pontos e, durante a troca, dois estilos conviveriam na tela. Ficam aqui como registro.</p>
<div data-mode="dark" class="spec"><div class="icons">{ic}</div></div>
</details>'''

def movimento():
    return f'''<h3>Movimento</h3>
<p>Pouco, e direto: uma troca de estado acontece na hora, sem crescer nem quicar. Uma coisa só se move por conta própria: o arco de quem está trabalhando.</p>
<div class="cols"><div>
<div class="tablewrap"><table>
<tr><th>O quê</th><th>Tempo</th><th>Curva</th><th>Observação</th></tr>
<tr><td>Troca de estado (ícone, linha da aba, texto)</td><td class="n">100 ms</td><td>linear</td><td>Troca de forma e cor, sem efeito.</td></tr>
<tr><td>Arco de “trabalhando”</td><td class="n">1,6 s por volta</td><td>linear</td><td>O único movimento contínuo. Para com a janela em segundo plano.</td></tr>
<tr><td>Passar o mouse, pressionar</td><td class="n">0–80 ms</td><td>linear</td><td>O fundo muda na hora.</td></tr>
<tr><td>Menu, paleta, diálogo, dica</td><td class="n">100 ms</td><td>ease-out</td><td>Só opacidade. Não desliza, não escala.</td></tr>
<tr><td>Aviso</td><td class="n">120 ms / 200 ms</td><td>ease-out / ease-in</td><td>Entra e sai por opacidade.</td></tr>
<tr><td>Redimensionar painel, arrastar aba</td><td class="n">0 ms</td><td>—</td><td>Segue o cursor.</td></tr>
</table></div>
</div><div>
<div data-mode="dark" class="spec" id="b-motion">
<div class="cellcap"><span class="eyebrow">O único movimento contínuo</span><span class="eyebrow">1,6 s por volta</span></div>
<div class="loop">{lamp("working", 32)}{lamp("working", 16)}{lamp("working", 12)}<span style="font-size:12.5px;color:var(--text-2)">O anel fica parado; só o arco gira.</span></div>
</div>
<div class="toolbar">{seg("#b-motion")}</div>
<p class="small"><b>Nunca se move:</b> a marca, os outros ícones, os fundos, o texto do terminal. Nada pisca nem pulsa: quem avisa que um agente passou a precisar de você é a notificação do sistema e o sino, não uma animação. <b>Movimento reduzido:</b> o arco fica parado; o anel com o arco em cima já diz “trabalhando”.</p>
</div></div>'''
