"""Direction D's section, parts 6 to 10: states, motion, components, Zed, cost and risks."""
from gp_lib import *

SHAPE = {"working": ("o anel do logo, seis segmentos; um aceso, dando a volta", "neutro"), "with_subagents": ("o mesmo anel com um anel pequeno dentro", "neutro"),
         "idle": ("anel inteiro, vazio", "neutro"), "ended": ("traço curto", "neutro, mais fraco"),
         "waiting_permission": ("disco cheio", "âmbar"), "waiting_plan": ("disco cheio", "âmbar"), "waiting_answer": ("disco cheio", "âmbar"),
         "waiting_you": ("anel com um ponto no centro", "âmbar"), "error": ("disco com um × recortado", "vermelho")}
def family(cls):
    cells = "".join(f'<div><span class="sizes">{st(s)}{st(s, 28)}</span><b>{NAMES[s]}</b><small>{PT[s]}</small></div>' for s in ORDER)
    return f'<div class="dz pane {cls}"><p class="cap">{"Hive Dark" if cls == "dk" else "Hive Light"} · 14 px e 2×</p><div class="stgrid">{cells}</div></div>'
def surfaces(cls, mode, v):
    o = STEPS[mode]
    rows = [("janela (árvore)", v["--bar"]), ("árvore, hover", o["window"][0] if mode == "dark" else v["--hover"]), ("árvore, selecionada", o["window"][1] if mode == "dark" else v["--selected"]),
            ("painel", v["--bg"]), ("aba ativa", o["pane"][1]), ("menu, diálogo", v["--panel"])]
    out = ""
    for name, bg in rows:
        worst = min(cr(v["--state-ended"], bg), cr(v["--amber-edge"], bg), cr(v["--state-error"], bg), cr(v["--state-idle"], bg))
        out += (f'<div class="row" style="background:{bg};padding:6px 10px;border-radius:6px;gap:14px"><span class="t3" style="font-size:11px;width:118px">{name}</span>'
                + "".join(st(s) for s in ORDER) + f'<span class="t3" style="font-size:11px;margin-left:auto">pior caso {worst:.1f}:1</span></div>')
    return f'<div class="dz {cls} still" style="display:flex;flex-direction:column;gap:4px;padding:10px">{out}</div>'
def tree(cls=""):
    def ag(s, title, sub, ctx, on=False, hot=False):
        lab = f"<i>{NAMES[s]}</i>" if hot else NAMES[s]
        return f'<div class="tr ag{" on" if on else ""}">{st(s)}<div><b>{title}</b><small>{lab} {sub}<u>{ctx}</u></small></div></div>'
    return (f'<div class="dz flush {cls}"><div class="tree" style="padding:6px 4px">'
            f'<div class="tr proj">{ph("CaretDown", 11)}{ph("Folder", 14)}shop</div>'
            f'<div class="tr wt">{ph("GitBranch", 13)}fix-login<span class="h"><span class="t3">↑3 ↓1</span><span class="add">+4</span><span class="del">−1</span></span></div>'
            + ag("waiting_permission", "Rate-limit the login endpoint", "", "ctx 23%", hot=True)
            + ag("working", "Fix the login redirect on Safari", "· 9m", "ctx 69%", on=True)
            + f'<div class="tr wt">{ph("GitBranch", 13)}feat-checkout<span class="h"><span class="add">+48</span><span class="del">−2</span></span></div>'
            + ag("waiting_you", "Checkout: coupon field", "4m", "ctx 34%", hot=True) + ag("with_subagents", "Search the session store", "· 1m", "ctx 11%")
            + ag("error", "Migrate the orders table", "", "ctx 80%", hot=True) + ag("idle", "Rename the helpers", "11m", "ctx 41%") + ag("ended", "Draft the changelog", "", "") + "</div></div>")
def chrome(cls=""):
    return (f'<div class="dz flush {cls}"><div class="tbar">{mark(16, "var(--amber-edge)")}Hive<span class="cnt">{ph("Bell", 14)}<b>2</b></span></div>'
            f'<div style="padding:0 8px 0 0;background:var(--bar)"><div class="pane-in"><div class="tabbar"><span class="tab">{st("waiting_permission")}Rate-limit the login endpoint</span>'
            f'<span class="tab on">{st("working")}Fix the login redirect on Safari<span class="x">×</span></span><span class="tab">{st("idle", 14, "data-muted")}Rename the helpers</span></div>'
            f'<div class="term"><span style="color:var(--t-blue)">~/projects/shop</span> <span style="color:var(--t-magenta)">fix-login</span> ❯ claude\n<span style="color:var(--t-green)">●</span> <b>Bash</b>(bun test src/auth)\n  <span style="color:var(--t-green)">✓ 12 pass</span>  <span style="color:var(--t-red)">✗ 1 fail</span></div></div></div>'
            f'<div class="sbar"><span class="dot"></span>WSL: Ubuntu <span>connected</span><span style="margin-left:auto">v0.37.1</span></div></div>')
def mbar(kind, bar, scale):
    amber, red = ("#a36a00", "#c2303b") if bar == "light" else ("#f9b434", "#ff7a7a")
    size = 18 * scale; h = 28 if scale == 1 else 52
    return (f'<div class="menubar {bar}" style="height:{h}px;font-size:{13 * scale}px"><span class="mb-left"><span>Hive</span><span>File</span><span>Edit</span></span>'
            f'<span class="mb-x mbi" style="opacity:1">{menubar_icon(kind, size, amber, red)}</span><span class="mb-clock">9:41</span></div>')
def s6():
    table = "".join(f"<tr><td><span class='dz lt pane chipst still'>{st(s)}</span></td><td><b>{NAMES[s]}</b></td><td>{PT[s]}</td><td>{SHAPE[s][0]}</td><td>{SHAPE[s][1]}</td></tr>" for s in ORDER)
    mb = ""
    for kind, name in (("calm", "Calmo: o Anel, como imagem modelo (a cor é do sistema)"), ("you", "Um agente precisa de você: ponto no centro e segmento âmbar"), ("error", "Erro: × no centro e segmento vermelho")):
        mb += f'<tr><td>{name}</td><td>{mbar(kind, "light", 1)}</td><td>{mbar(kind, "dark", 1)}</td><td>{mbar(kind, "light", 2)}</td><td>{mbar(kind, "dark", 2)}</td></tr>'
    def notif(cls): return (f'<div class="notif {cls}"><span class="app">{mark(20, "#f9b434", "")}</span><div><b>fix-login · waiting for permission</b>Claude wants to run: bun test src/auth</div></div>')
    return f'''<div id="d-s6"><h3>Estados dos agentes</h3>
<p class="sub">A assinatura do Hive nesta direção. Uma família redonda de sete formas, desenhada 1:1 em 14 px, com traço de 1,5 px. A forma diz o estado; a cor diz de quem é a vez. Não há desenho dentro do círculo: nada de “!”, “?” ou balão.</p>
<div class="pair">{family("dk")}{family("lt")}</div>
<div class="tablewrap"><table><tr><th></th><th>Estado (texto do app)</th><th>Quer dizer</th><th>Forma</th><th>Cor</th></tr>{table}</table></div>
<ul>
<li><b>Sai do logo.</b> O anel de seis segmentos é o Anel visto de frente. Trabalhando, um segmento acende e dá a volta, como o segmento aceso do logo.</li>
<li><b>Três pedidos, uma forma.</b> Permissão, plano e pergunta usam o mesmo disco cheio: nos três o agente parou e só continua com a sua resposta. O tipo está escrito na linha de baixo, que é onde se lê de qualquer jeito. <b>O custo:</b> numa aba não há linha de baixo. Ali a Direção D pura não distingue permissão, plano e pergunta: os três são o mesmo disco âmbar. O <code>docs/hive.md</code> decide o contrário (“os três 🟡 … se distinguem pelo ícone”); está marcado em <a href="#d-s9">O que muda</a>.</li>
<li><b>Disco cheio e anel com ponto.</b> Disco cheio: parado até você responder. Anel com ponto: terminou a vez dele, a próxima é sua, sem pressa.</li>
<li><b>Nunca só pela cor.</b> As sete formas são diferentes entre si em preto e branco. O vermelho tem o ×; o âmbar não tem nada dentro.</li>
<li><b>Já visto.</b> Quando você está olhando o agente, o glifo dele perde a cor e mantém a forma (como hoje).</li>
</ul>
<h4>Os nove estados, capturados do app</h4>
<p>A mesma árvore, hoje e na Direção D. De cima para baixo: com subagentes, pede permissão, é a sua vez, pede aprovar o plano, erro, encerrado, trabalhando, ocioso, fez uma pergunta. Há também cinco linhas de subagente, em 11 px.</p>
{seg("#d-nine", "Tema das capturas")}
<div class="crops" id="d-nine" data-mode="dark">{tree_shot("today", "Hoje: nove estados, sete cores, ícones Phosphor.")}{tree_shot("d", "Direção D: os mesmos nove estados em sete formas e três cores.")}
<div class="col" style="max-width:440px;gap:0"><p style="margin:0"><b>O que olhar.</b></p><ul>
<li>Os três discos cheios (permissão, plano, pergunta) são idênticos. A frase ao lado é que diz qual é.</li>
<li>“Trabalhando” e “com subagentes” são o mesmo anel pontilhado; o segundo tem um anel pequeno dentro.</li>
<li>Erro é o único vermelho e o único com ×. Encerrado é um traço.</li>
<li>Nas linhas de subagente, em 11 px, o anel pontilhado ainda se lê como anel, mas os segmentos não se contam.</li>
<li>O tempo aparece inteiro em todas as linhas. Nas três linhas de pedido o “ctx” saiu para o nome do estado caber; hoje, nessas linhas, o tempo é que é cortado.</li>
</ul></div></div>
<h4>Em cada superfície</h4>
<p>Todo glifo tem 3:1 ou mais onde pode aparecer, inclusive os segmentos apagados do anel. No tema claro o disco âmbar tem uma borda mais escura, e é ela que garante os 3:1: o preenchimento vivo sozinho tem {amber_light()[0]}:1 a {amber_light()[1]}:1; a borda tem {amber_light()[2]}:1 no pior caso.</p>
<div class="pair">{surfaces("dk", "dark", D)}{surfaces("lt", "light", L)}</div>
<h4>No lugar: árvore, abas, barra de título e barra de status</h4>
<div id="d-live" data-mode="dark">{seg("#d-live")}
<div class="pair" style="grid-template-columns:300px 1fr">{tree()}{chrome()}</div></div>
<p>Na barra de título, o segmento do logo acende em âmbar e a contagem aparece como número, sem selo. Na barra de status nada muda de cor: ela diz a conexão, em cinza.</p>
<h4>Fora da janela</h4>
<div class="tablewrap"><table><tr><th>Barra de menus</th><th>Clara, 1×</th><th>Escura, 1×</th><th>Clara, 2×</th><th>Escura, 2×</th></tr>{mb}</table></div>
<div class="pair">{notif("light")}{notif("dark")}</div>
<p>A notificação do sistema usa o ícone do app e o texto do estado. O Hive não desenha nada nela além disso.</p>
</div>'''

def s7():
    rows = [("Hover em linha, aba e botão", "cor de fundo", "140 ms", "ease-out, <code>cubic-bezier(.25,.46,.45,.94)</code>"),
            ("Pressionar", "o fundo vai um degrau adiante; sem encolher", "140 ms", "a mesma"),
            ("Menu, seletor, dica", "opacidade e 4 px de subida", "140 ms para abrir, 100 ms para fechar", "a mesma"),
            ("Diálogo e paleta", "opacidade e 8 px; o fundo escurece junto", "180 ms", "a mesma"),
            ("Troca de estado de um agente", "um glifo some e o outro aparece, no mesmo lugar", "200 ms", "a mesma"),
            ("Aviso", "entra em 180 ms; some em 300 ms no fim da vida (como hoje)", "180 / 300 ms", "ease-out / ease-in"),
            ("Trabalhando", "o segmento aceso dá a volta no anel", "1,5 s por volta, contínuo", "linear"),
            ("Anel de foco", "aparece na hora", "0 ms", "nenhuma")]
    t = "".join(f"<tr><td><b>{a}</b></td><td>{b}</td><td>{c}</td><td>{d}</td></tr>" for a, b, c, d in rows)
    live = f'''<div id="d-motion" data-mode="dark">{seg("#d-motion")}
<div class="trio">
<div class="dz pane mo"><p class="cap">Hover e pressionar: passe o mouse e clique</p><div class="row"><button class="btn primary">Create worktree</button><button class="btn secondary">Cancel</button><button class="btn ghost">Refresh</button></div>
<div class="tree" style="padding:0;max-width:none"><div class="tr wt" style="padding-left:8px">{ph("GitBranch", 13)}fix-login</div><div class="tr wt" style="padding-left:8px">{ph("GitBranch", 13)}feat-checkout</div></div>
<p class="cap" style="margin:6px 0 0">Foco: use Tab aqui dentro</p><div class="row"><button class="btn secondary">Cancel</button><input class="inp" style="width:150px" placeholder="Worktree name"></div></div>
<div class="dz pane mo"><p class="cap">Abrir e fechar: 140 ms, 4 px</p><button class="btn secondary" data-d-toggle="#d-pop" data-d-class="open">Abrir o menu</button>
<div class="menu pop" id="d-pop" style="width:180px"><span>{ph("TerminalWindow")}New terminal here</span><span>{ph("Copy")}Copy path</span><i></i><span class="danger">{ph("Trash")}Delete…</span></div></div>
<div class="dz pane mo"><p class="cap">Troca de estado: 200 ms</p><div class="row"><span class="swap" id="d-swap">{st("working")}{st("waiting_permission")}</span><span>Rate-limit the login endpoint</span></div>
<button class="btn secondary" data-d-toggle="#d-swap" data-d-class="b">Trocar o estado</button>
<p class="cap" style="margin:6px 0 0">O único movimento contínuo</p><div class="row">{st("working")}{st("working", 28)}{st("with_subagents")}{st("with_subagents", 28)}</div></div>
</div></div>'''
    return f'''<div id="d-s7"><h3>Movimento</h3>
<p class="sub">Curto e sempre com a mesma curva. Só uma coisa se move sozinha: o anel de um agente trabalhando.</p>
<div class="tablewrap"><table><tr><th>O quê</th><th>Como</th><th>Duração</th><th>Curva</th></tr>{t}</table></div>
{live}
<ul>
<li><b>Movimento reduzido.</b> Com “reduzir movimento” ligado no sistema, todas as transições acima viram troca imediata e o anel para, com um segmento aceso. As amostras desta página obedecem à mesma regra.</li>
<li><b>Janela em segundo plano.</b> O anel pausa, como hoje (D19.8).</li>
<li><b>O que não se move.</b> Nada pulsa, pisca ou balança para chamar você. Quem chama é a cor, parada.</li>
</ul>
</div>'''

def s8():
    return f'''<div id="d-s8"><h3>Componentes</h3>
<p class="sub">As peças de uso geral, vivas, com as medidas desta direção. Passe o mouse, clique e use Tab. A segunda linha de cada grupo mostra os estados forçados, para comparar parados.</p>
<div class="note"><p><b>Estas peças são uma pele.</b> Botão, campo, menu, diálogo, aviso, dica e estado vazio têm aqui cores, cantos e medidas novas sobre a estrutura de hoje. O diálogo é um cartão no centro com rótulos empilhados. O menu tem um ícone em cada linha. O aviso é um cartão no canto, com um ×. O estado vazio é logo, título, frase e botão. Nenhuma dessas peças tem uma decisão que seja só do Hive. A <a href="#r">seção 6</a> mostra essas peças desenhadas; a Direção D pura fica com o que está aqui.</p></div>
<div id="d-comp" data-mode="dark">{seg("#d-comp")}
<div class="pair">
<div class="dz pane"><p class="cap">Botões: principal neutro invertido, linha fina, discreto</p>
<div class="row"><button class="btn primary">Create worktree</button><button class="btn secondary">Cancel</button><button class="btn ghost">{ph("ArrowsClockwise", 13)}Refresh</button><button class="btn primary">Add project <kbd>⇧⌘O</kbd></button><button class="btn" disabled>Commit</button></div>
<div class="sep"></div><p class="cap">Repouso · hover · pressionado · foco</p>
<div class="row"><span class="btn primary">Create</span><span class="btn primary is-hover">Create</span><span class="btn primary is-press">Create</span><span class="btn primary is-focus">Create</span></div>
<div class="row" style="margin-top:10px"><span class="btn secondary">Cancel</span><span class="btn secondary is-hover">Cancel</span><span class="btn secondary is-press">Cancel</span><span class="btn secondary is-focus">Cancel</span></div>
<div class="row" style="margin-top:10px"><span class="btn ghost">Refresh</span><span class="btn ghost is-hover">Refresh</span><span class="btn ghost is-press">Refresh</span><span class="btn ghost is-focus">Refresh</span></div></div>
<div class="dz raised"><p class="cap">Campos, sobre a superfície de diálogo</p>
<div class="col" style="gap:12px;align-items:stretch">
<label class="fld"><span>Worktree name</span><input class="inp" value="coupon-codes"></label>
<label class="fld"><span>Com foco</span><span class="inp is-focus">coupon-codes</span></label>
<label class="fld"><span>Inválido</span><span class="inp bad">coupon codes</span><span class="hint bad">A name cannot contain spaces.</span></label>
<label class="fld"><span>Seletor</span><span class="inp">shop {ph("CaretDown", 12)}</span></label>
<div class="row" style="gap:18px"><label class="chk"><input type="checkbox" checked>Open a terminal</label><label class="chk"><input type="checkbox">Start claude</label><label class="chk swt"><input type="checkbox" checked>Notify me</label>
<span class="segm"><span class="on">Names</span><span>Contents</span></span></div></div></div>
</div>
<div class="trio" style="margin-top:14px">
<div class="dz pane"><p class="cap">Menu</p><div class="menu"><span>{ph("TerminalWindow")}New terminal here</span><span>{ph("Play")}Run: test<kbd>⌘R</kbd></span><span class="on">{ph("Copy")}Copy path</span><i></i><span class="danger">{ph("Trash")}Delete…</span></div>
<div class="sep"></div><p class="cap">Dica</p><span class="tip">Refresh <kbd>⌘R</kbd></span></div>
<div class="dz pane"><p class="cap">Diálogo, sobre o fundo escurecido</p><div class="scrim"><div class="dlg"><header>Delete worktree<button class="btn ghost" style="width:24px;padding:0;justify-content:center">{ph("X", 13)}</button></header>
<div class="body"><p class="t2">fix-login has 2 files with changes that are not committed.</p></div><footer><button class="btn secondary">Cancel</button><button class="btn primary">Delete</button></footer></div></div></div>
<div class="dz pane"><p class="cap">Aviso</p><div class="toast"><p>Pushed fix-login to origin</p><button class="btn ghost" style="width:24px;padding:0;justify-content:center">{ph("X", 13)}</button></div>
<div class="toast" style="margin-top:10px">{st("error")}<p>Could not push fix-login</p><button class="btn ghost" style="color:var(--text);font-weight:500">Retry</button></div>
<div class="sep"></div><p class="cap">Estado vazio: uma frase, uma ação</p><div class="empty" style="padding:6px 0 0">{mark(24, "currentColor")}<b>No project open</b><p class="t2">Add a project to follow the agents running in its worktrees.</p><button class="btn primary">Add project <kbd>⇧⌘O</kbd></button></div></div>
</div>
<p class="lab" style="margin-top:14px">Abas, linhas da árvore e barras estão vivas em “Estados dos agentes”, acima.</p>
</div>
<ul class="cols2">
<li><b>Botão.</b> 28 px, canto 6. O principal é o inverso do tema: claro no escuro, escuro no claro. Só um por tela.</li>
<li><b>Campo.</b> 28 px (hoje 30), fundo um degrau abaixo da superfície, linha fina. Com foco, a linha fica mais forte, em cinza.</li>
<li><b>Caixa e chave.</b> Neutras: marcadas ficam na cor do texto. A chave é a única forma em cápsula.</li>
<li><b>Menu.</b> Canto 8, itens com canto 4 e 26 px; o perigo é texto vermelho, sem fundo.</li>
<li><b>Diálogo.</b> Canto 10, título em 14/600, sem linha sob o título.</li>
<li><b>Aviso.</b> Um cartão com linha fina. Sai a faixa colorida da esquerda; um erro leva o glifo de erro.</li>
<li><b>Estado vazio.</b> O logo pequeno em uma cor, uma frase, uma ação. O bloco de exemplo saiu da tela.</li>
<li><b>Tecla.</b> No fim de uma linha de menu ou da paleta, é texto. Nas dicas, um retângulo discreto, sem borda.</li>
</ul>
</div>'''

def od(mode, cap):
    src = f"img/d/od-states-window-{mode}.webp"
    return f'<figure class="shot"><img src="{src}" alt="{esc(cap)}"{dims(src)} loading="lazy"><figcaption>{cap}</figcaption></figure>'
def s9():
    return f'''<div id="d-s9"><h3>O que fica do Zed, o que sai</h3>
<div class="pair"><div><h4>Fica</h4><ul>
<li>O layout: árvore, abas, terminal, painel direito, barra de status.</li>
<li>A densidade: as mesmas alturas de linha (com até 2 px de diferença) e os mesmos tamanhos de letra.</li>
<li>Temas claro e escuro por arquivo, e One Dark e One Light como temas opcionais.</li>
<li>Os ícones Phosphor em tudo que não é estado de agente.</li>
<li>Todos os atalhos.</li></ul></div>
<div><h4>Sai → entra</h4><ul>
<li>One Dark como padrão → Hive Dark e Hive Light, cinzas sem azul.</li>
<li>Azul no botão principal, no foco e na aba ativa → neutro invertido e cinzas.</li>
<li>Sete cores de estado (verde, azul, roxo, amarelo, laranja, vermelho, cinza) → três famílias: neutro, âmbar, vermelho.</li>
<li>Amarelo em “modificado” no git → azul, só nos temas Hive.</li>
<li>IBM Plex Sans e Hive Mono → Inter e Geist Mono.</li>
<li>Painéis planos separados por linhas em toda parte → um painel embutido.</li>
<li>Abas quadradas com divisórias → abas arredondadas com preenchimento neutro.</li>
<li>Rótulos em maiúsculas nos Ajustes → caixa normal.</li>
<li>Faixa colorida nos avisos → cartão com linha fina.</li></ul></div></div>
<h4>O que o arquivo de tema ainda pode trocar</h4>
<p>O formato de hoje (<code>docs/themes.md</code>) já cobre: todas as cores (superfícies, texto, linhas, as sete cores de estado, git, diff, sintaxe e as 16 do terminal), as famílias de letra, a escala de cantos, a largura do anel de foco e as alturas de barras, linhas, botões e campos. Hive Dark e Hive Light seriam dois arquivos nesse formato.</p>
<p><b>Falta uma chave.</b> O formato tem uma cor só para os pedidos (<code>states.permission</code>). No tema claro o disco usa duas: o âmbar vivo por dentro e o âmbar escuro na borda. O arquivo de tema precisa de uma chave nova para o preenchimento. Sem ela, o disco claro fica inteiro no âmbar escuro. Os degraus de hover e seleção por superfície seriam derivados do par que o tema declara; no protótipo estão escritos à mão para Hive Dark e Hive Light.</p>
<h4>O que é identidade fixa e o que o tema troca</h4>
<p><b>Fixo, com qualquer tema:</b> as sete formas dos estados, o painel embutido, as abas, a contagem como número, o logo, as durações e a curva do movimento. <b>Do tema:</b> todas as cores e as letras.</p>
<p><b>“Três cores” e “âmbar só para você” são dos temas Hive Dark e Hive Light, não da identidade.</b> Com One Dark, One Light ou um tema seu, as formas ficam e as cores voltam a ser as do tema: o disco de pedido fica no amarelo do tema, “é a sua vez” volta a ser laranja, ocioso volta a ser verde, e o amarelo continua em “modificado” no git. O anel de quem trabalha fica neutro em qualquer tema: o azul de “trabalhando” e o roxo de “com subagentes” são as duas cores de estado do tema que a Direção D não usa. A letra também é a do tema (IBM Plex Sans).</p>
<div class="grid g2">{od('dark', 'Direção D com o tema One Dark: os nove estados. As formas são as da D; as cores e a letra são do One Dark.')}{od('light', 'Direção D com o tema One Light, a mesma tela.')}</div>
<p class="src">Capturas do app com a folha de estilo e o desenho dos estados da Direção D sobre os dois temas embutidos, sem o par de temas da direção. A <a href="#r">seção 6</a> mostra a recomendada e a D também com um tema de usuário.</p>

<h4>O que muda</h4>
<p class="sub">Cada linha é uma decisão do <code>docs/hive.md</code>, um padrão do protótipo ou a escolha registrada de uma tarefa que a Direção D muda. A coluna do meio é o que vale hoje.</p>
<div class="tablewrap"><table>
<tr><th>Muda</th><th>Hoje</th><th>Com a Direção D</th></tr>
<tr><td><b>muda #23</b></td><td>Tema escuro inicial com a linguagem visual do Zed (One Dark como referência); One Light opcional.</td><td>O padrão passa a ser Hive Dark e Hive Light. One Dark e One Light ficam como temas opcionais. Não está decidido aqui se uma instalação que hoje está no One Dark padrão passa para o Hive Dark: é uma pergunta da seção 7.</td></tr><tr><td><b>muda o mapa de estados: as cores<br><small><code>docs/hive.md</code>, “Mapeamento de estados”, linhas 279 a 293</small></b></td><td>Sete cores: ocioso verde, trabalhando azul, com subagentes roxo, os três pedidos amarelo, aguardando você laranja, erro vermelho, encerrado cinza.</td><td>Três famílias. Trabalhando, com subagentes, ocioso e encerrado ficam neutros: perdem o azul, o roxo e o verde. “Aguardando você” (urgência média) passa a usar o mesmo âmbar dos três pedidos (urgência alta). O que os separa é a forma: anel com ponto contra disco cheio.</td></tr><tr><td><b>muda o mapa de estados: os três pedidos<br><small>a mesma seção: “Os três 🟡 têm a mesma cor e urgência e se distinguem pelo ícone”</small></b></td><td>Permissão, plano e pergunta têm a mesma cor e um ícone cada um.</td><td>Os três são o mesmo disco cheio. O tipo está só na frase ao lado. <b>Numa aba, onde não há frase, a Direção D pura não distingue os três.</b></td></tr><tr><td><b>muda #32: paleta, formas e letra</b></td><td>O protótipo é a referência de paleta, das formas dos estados (sete desenhos: triângulo com “!”, disco com ×, anel com ponto, disco que pulsa, três discos ligados, disco com visto, quadrado), de letra e de medidas.</td><td>Paleta, formas dos estados e letra passam a ser as desta direção. Do protótipo fica uma forma: o anel com ponto de “aguardando você”. Layout, telas e glossário do protótipo continuam valendo.</td></tr><tr><td><b>muda #32: medidas</b></td><td>Barras de 34 px, campos de 30 px, linha de projeto de 26 px, linha de subagente de 18 px, cantos 3/4/6/8, anel de foco de 1 px.</td><td>Barras de 36 px, campos de 28 px, linha de projeto de 28 px, linha de subagente de 20 px, cantos 4/6/8/10, anel de foco de 2 px com 2 px de folga.</td></tr><tr><td><b>muda #32: construção</b></td><td>Painéis planos lado a lado, separados por linhas de 1 px.</td><td>A área de trabalho (terminal e painel direito) vira um painel embutido, com canto de 10 px e 8 px de moldura à direita. Árvore, barra de título e barra de status viram uma superfície só.</td></tr><tr><td><b>muda #32: abas</b></td><td>Abas retangulares de 34 px, com uma divisória entre elas; a ativa tem a cor do fundo.</td><td>Abas de 28 px com canto de 6 px, sem divisórias; a ativa tem um preenchimento neutro.</td></tr><tr><td><b>muda #32: a cor de destaque</b></td><td>Azul no botão principal, no anel de foco e nos links. A frase do estado em amarelo (pedidos) ou vermelho (erro).</td><td>Botão principal neutro invertido (claro no escuro, escuro no claro), foco na cor do texto, links sublinhados. A frase do estado fica neutra; a cor fica só no glifo.</td></tr><tr><td><b>muda #32: primeiro uso e contagem</b></td><td>A tela de primeiro uso mostra um caminho de exemplo. A contagem de pendentes é um selo sobre o sino (no protótipo, um botão âmbar “N pendentes”).</td><td>Uma frase e uma ação, sem o exemplo. A contagem é um número âmbar ao lado do sino cinza.</td></tr><tr><td><b>muda #54 (só os estados)</b></td><td>Ícones só do Phosphor, para estados e sistema; nenhum SVG desenhado à mão além do logo.</td><td>Phosphor fica em tudo, menos nos nove estados dos agentes, que passam a ser sete formas desenhadas à mão.</td></tr><tr><td><b>muda #55</b></td><td>Hive Mono (IBM Plex Mono com as ligaduras do Fira Code) no terminal e no editor; a interface em IBM Plex Sans.</td><td>Inter na interface e Geist Mono no terminal e no editor (OFL 1.1, embutidas). Manter a Hive Mono é possível e não custa nada; perde-se o parentesco com a Inter.</td></tr><tr><td><b>ajusta a 18.5<br><small>tarefa, não decisão numerada</small></b></td><td>O hexágono da barra de menus só muda de cor: preto, como imagem modelo, quando calmo; na cor do estado quando não.</td><td>O Anel como imagem modelo. Quando alguém precisa de você a forma também muda: ponto no centro e segmento âmbar; no erro, × e segmento vermelho.</td></tr><tr><td><b>ajusta a 10.3<br><small>tarefa; o protótipo não tem aviso</small></b></td><td>O aviso tem uma faixa de cor na borda esquerda: vermelha no erro, na cor de destaque na informação.</td><td>Cartão com linha fina, sem faixa. O erro leva o glifo de erro.</td></tr><tr><td><b>ajusta a 28.6 e a 28.24<br><small>tarefas</small></b></td><td>No git, “modificado” é amarelo e “renomeado” é azul (One Dark e One Light).</td><td>Só em Hive Dark e Hive Light: “modificado” passa a azul e “renomeado” a verde-água, para o amarelo não aparecer fora de “precisa de você”. One Dark e One Light ficam como estão.</td></tr><tr><td><b>ajusta o formato do tema<br><small><code>docs/themes.md</code> (28.16)</small></b></td><td>Uma cor para os pedidos: <code>states.permission</code>.</td><td>Uma chave a mais, para o preenchimento do disco no tema claro.</td></tr><tr><td><b>padrões do app de hoje<br><small>sem decisão numerada</small></b></td><td>Avisos de conflito, de pasta, de uso e de host em amarelo. Ponto de “conectado” verde. Destaque de busca amarelo. Rótulos de grupo em maiúsculas nos Ajustes.</td><td>Avisos em texto neutro, com o ícone que já têm. Ponto de “conectado” cinza. Destaque de busca em azul discreto. Rótulos em caixa normal.</td></tr><tr><td><b>a linha do agente<br><small>sem decisão numerada</small></b></td><td>Quando a segunda linha não cabe, o tempo e a atividade são cortados juntos (“3…”).</td><td>O nome do estado e o tempo nunca são cortados; a atividade cede primeiro e depois o contexto sai da linha.</td></tr>
<tr><td><b>não muda #35</b></td><td colspan="2">Todos os atalhos ficam como estão.</td></tr>
<tr><td><b>não muda #34</b></td><td colspan="2">Os textos da interface e o glossário ficam como estão.</td></tr>
</table></div>
</div>'''

def s10():
    cost = [("33.3", "Árvore, barra de título, barra de status, ícone da barra de menus", "Entram aqui primeiro o par de temas como padrão, as duas fontes embutidas com a licença e o componente dos estados (sete formas, dois tamanhos, movimento e movimento reduzido). Depois: o painel embutido (um elemento em volta de terminal e painel direito), a hierarquia da árvore, os degraus de hover por superfície, a contagem e o logo na barra de título, as três imagens do ícone da barra de menus em 1× e 2×.", 8),
            ("33.4", "Abas, terminais e divisões", "Abas arredondadas dentro do painel; foco de divisão e alvo de arrastar em neutro; paleta do terminal (dado do tema); Geist Mono como fonte padrão do terminal.", 3),
            ("33.5", "Editor, diff e revisões", "Sintaxe e diff são dados do tema; conferir linha ativa, busca, marcas da margem e comentários sem a cor de destaque.", 3),
            ("33.6", "As vistas do painel direito", "Trilho de ícones, cabeçalhos, segmentado, campo de busca, linhas e estados vazios de uma frase em cada vista.", 3),
            ("33.7", "Diálogos, Ajustes, paleta, menus e avisos", "Ordem dos botões, campos de 28 px, caixa e chave próprias, a receita de sombra, títulos em caixa normal, aviso sem faixa.", 3),
            ("33.8", "Os fluxos", "Nenhum trabalho de identidade próprio: só confere.", 0),
            ("33.9", "Palavras, acessibilidade e sensação", "Refazer a conferência de contraste com os degraus por superfície; movimento reduzido; os valores de movimento; refazer as imagens de referência dos testes.", 2)]
    t = "".join(f"<tr><td class='n'>{a}</td><td><b>{b}</b></td><td>{c}</td><td class='n'>{d}</td></tr>" for a, b, c, d in cost)
    cut = [("Desenhos dentro do disco âmbar.", "A primeira versão tinha “!”, “?”, três linhas e três pontos. Eram pictogramas de estoque, e o “!” lia como alerta. Ficou a forma pura."),
           ("O visto dentro do anel de ocioso.", "Ocioso é um anel vazio; encerrado, um traço."),
           ("Âmbar na frase do estado.", "“waiting for permission” ficou neutra. O âmbar ficou só no glifo."),
           ("Peso 500 na frase de quem espera.", "Com o título também em 500, a linha ficava pesada. A frase muda de cor, não de peso."),
           ("Anel de trabalho por opacidade.", "Os segmentos apagados a 38% sumiam na linha selecionada. Agora são uma cor de verdade, com 3:1."),
           ("Glifos de 16 px e recuo de 6 px na árvore.", "Cortavam nomes que hoje aparecem inteiros. Voltou a 14 px e o recuo foi descontado."),
           ("A sombra do painel embutido e a do segmentado.", "Nada parado na janela tem sombra."),
           ("O desfoque atrás dos diálogos.", "Não se lia na captura."),
           ("O tom lilás dos cinzas.", "A primeira paleta tinha croma 0,003 puxando para o azul; no tema claro a barra parecia lilás ao lado do painel branco. Agora R, G e B diferem em no máximo 1."),
           ("O quase preto.", "A primeira paleta tinha L 0,17 a 0,24, igual à dos vizinhos. Voltou à luminosidade de hoje."),
           ("Rótulos em maiúsculas nos Ajustes.", "Caixa normal."),
           ("O bloco de exemplo do primeiro uso.", "O estado vazio ficou com uma frase e uma ação."),
           ("Âmbar e verde fora dos estados.", "Avisos, progresso pausado e o ponto de “conectado” ficaram neutros."),
           ("A faixa colorida do aviso.", "Virou um cartão com linha fina."),
           ("As caixas de tecla nas linhas da paleta e dos menus.", "Treze caixas cinza em coluna. O atalho no fim de uma linha é texto; a caixa fica nas dicas, onde a tecla é o assunto."),
           ("O sino âmbar.", "Na barra de título havia três coisas âmbar: o segmento do logo, o sino e o número. O sino ficou cinza."),
           ("O anel em volta do seletor de espaços aberto.", "Aberto, ele ganha um preenchimento neutro. O anel fica para o foco pelo teclado.")]
    return f'''<div id="d-s10"><h3>Custo e riscos</h3>
<p class="sub">Quase tudo é folha de estilo e dados do tema. O trabalho novo de verdade são duas peças: o componente dos estados e o painel embutido.</p>
<div class="tablewrap"><table><tr><th class="n">Passada</th><th>Onde</th><th>O que se faz</th><th class="n">Pontos</th></tr>{t}
<tr><td></td><td><b>Total</b></td><td>Faixa provável: 16 a 24 pontos. O que move a faixa é o painel embutido (tela cheia, divisões, painel direito fechado) e quantas vistas do painel direito precisam de retoque.</td><td class="n"><b>22</b></td></tr></table></div>
<p class="src">O ícone do app (o procedimento da tarefa 18.44) não está nestes pontos: é da marca e custa o mesmo em qualquer direção; a seção 3 diz quanto. Separar o tempo da atividade na linha do agente é uma mudança pequena no componente da árvore e cabe nos 8 pontos da 33.3.</p>
<details><summary>O que as quatro rodadas anteriores cortaram (17 itens)</summary>
<p>O teste foi um só: “um designer de produto experiente chamaria isto de exagerado?”. Depois de cada captura li as telas, uma por uma, no escuro e no claro, e tirei o que não passava. Foram quatro rodadas.</p>
<ul class="cols2">{"".join(f"<li><b>{a}</b> {b}</li>" for a, b in cut)}</ul></details>
<h4>O teste “feito por IA”, com as duas metades</h4>
<p>A primeira metade procura exagero: foi o que derrubou a direção C. A segunda procura o modelo pronto: o que um gerador de app entrega quando ninguém decide nada. A Direção D passa na primeira e falha na segunda.</p>
<div class="tablewrap"><table><tr><th>Sinal</th><th>Na Direção D</th><th>Onde se vê</th></tr><tr><th colspan="3">Exagero</th></tr><tr><td>Um conceito em cada peça</td><td>não</td><td></td></tr><tr><td>Um pictograma para tudo</td><td>não</td><td>Os estados não têm desenho dentro; o resto são os ícones de hoje.</td></tr><tr><td>Brilho</td><td>não</td><td></td></tr><tr><td>Gradiente</td><td>não</td><td></td></tr><tr><td>Movimento de enfeite</td><td>não</td><td>Só o anel de quem trabalha se move.</td></tr><tr><td>Metáfora nas palavras</td><td>não</td><td>Os textos são os de hoje.</td></tr><tr><th colspan="3">Modelo pronto</th></tr><tr><td>Grafite neutro e linhas finas como a ideia inteira</td><td class="bad">sim</td><td>Todas as telas.</td></tr><tr><td>Inter e Geist por padrão</td><td class="bad">sim</td><td>Inter e Geist Mono.</td></tr><tr><td>Botão principal branco invertido</td><td class="bad">sim</td><td>Diálogo e primeiro uso.</td></tr><tr><td>Abas em pílula</td><td class="bad">em parte</td><td>Abas arredondadas (canto de 6 px) com preenchimento.</td></tr><tr><td>Cartão no centro com rótulos empilhados</td><td class="bad">sim</td><td>New worktree e Ajustes.</td></tr><tr><td>Estado vazio de ícone, título, frase e botão</td><td class="bad">sim</td><td>Primeiro uso.</td></tr><tr><td>Aviso em cartão no canto, com ×</td><td class="bad">sim</td><td>O aviso; sem ícone, a não ser no erro.</td></tr><tr><td>Um ícone em cada linha de menu</td><td class="bad">sim</td><td>Menu de contexto e lista dos Ajustes.</td></tr><tr><td>Cantos de 6 a 10 px em tudo</td><td class="bad">sim</td><td>Botão, campo, aba, menu, diálogo, painel.</td></tr><tr><td>Rótulos pequenos em maiúsculas</td><td>não</td><td>Tirados nesta direção.</td></tr><tr><td>Selos em pílula</td><td>não</td><td>A contagem é um número.</td></tr></table></div>
<p><b>Resultado:</b> nenhum dos 6 sinais de exagero; 8 dos 11 sinais de modelo pronto, e mais um em parte.</p>
<h4>Riscos</h4>
<ul>
<li><b>Parece um modelo pronto: é o risco principal.</b> Você descartou a direção C por parecer “100% feito por IA”. A Direção D tem a outra forma do mesmo problema. Grafite neutro, linhas finas, cantos de 6 a 10 px, Inter com Geist Mono e botão principal branco são a saída padrão dos geradores de app por IA. O teste acima encontra 8 de 11 sinais. O que é só do Hive aqui são os estados, a regra do âmbar e o logo. Diálogo, menu, aviso, seletor, dica e Ajustes são peças de prateleira com outra cor. Se você gosta da calma da D mas quer que ela seja do Hive, a <a href="#r">seção 6</a> é essa tentativa.</li>
<li><b>Numa aba, três pedidos iguais.</b> Permissão, plano e pergunta são o mesmo disco; na aba não há a frase que os separa.</li>
<li><b>O contexto some em três linhas.</b> Para o tempo nunca ser cortado, o “ctx” sai das linhas de permissão, plano e pergunta na árvore de 264 px.</li>
<li><b>Anonimato entre os vizinhos.</b> Os vizinhos são Linear, Raycast e Cursor: cinzas neutros, Inter, cantos de 6 a 8, um destaque usado com parcimônia. Numa captura sem nenhum agente esperando, a Direção D pode passar por um app dessa família. O que a faz ser do Hive são quatro detalhes: as sete formas dos estados, que saem do logo; a regra do âmbar, que só existe quando é a sua vez; o logo que acende na barra de título e na barra de menus; e o grafite na luminosidade de hoje, quando os vizinhos são quase pretos. <b>São suficientes?</b> Em uso, sim: o Hive se reconhece no momento em que um agente chama, e é para isso que ele serve. Parado, numa imagem, menos que a A e a B. É a troca que “moderno” pede, e convém decidir sabendo disso.</li>
<li><b>Inter é a letra mais comum desta família de apps.</b> Soma ao anonimato. Manter a IBM Plex Sans de hoje é possível e barato; a janela ficaria um pouco mais larga de letra e menos “de agora”.</li>
<li><b>Texto secundário mais perto do principal no escuro.</b> É o preço de manter a luminosidade de hoje com o piso de 4,5:1 na superfície mais clara. A hierarquia da árvore se apoia em peso e tamanho, não só em cor, para compensar.</li>
<li><b>Três pares de hover e seleção.</b> É mais uma coisa para um autor de tema entender. A saída é derivar os outros dois pares do declarado, como descrito acima.</li>
<li><b>O painel embutido tem casos de borda.</b> Tela cheia, painel direito fechado, divisões e a alça de redimensionar passam a ter um canto arredondado por perto. No protótipo, terminal e painel direito são dois elementos com bordas combinadas; no app precisam de um elemento em volta.</li>
<li><b>O anel em 11 px.</b> Nas linhas de subagente os seis segmentos ficam no limite do que se distingue. Lê-se como “anel pontilhado”, o que basta, mas não é exato como em 14 px.</li>
<li><b>Dois tons de âmbar no claro.</b> O âmbar vivo não tem 3:1 sobre branco; o disco leva uma borda mais escura e o número da barra de título usa o tom escuro.</li>
<li><b>Trocar a Hive Mono.</b> Muda a #55 por inteiro. Nas capturas, a mesma linha do terminal termina no mesmo ponto que hoje: a largura da célula não muda, então o terminal mantém as colunas.</li>
</ul>
<h4>Não verificado</h4>
<ul>
<li>O movimento reduzido e a janela em segundo plano não foram capturados: estão descritos, e as amostras desta página obedecem à preferência do sistema.</li>
<li>As capturas são do WebKit do Playwright em 1×, no transporte de teste; não são da janela do Tauri.</li>
<li>O Arc não foi medido; do macOS 26 usei só material público.</li>
<li>Nas capturas dos Ajustes o seletor de tema mostra “One Dark” e “One Light”: são dados do transporte de teste, não nomes desta direção.</li>
<li>Com One Dark e One Light, os degraus de hover e seleção por superfície ainda são os dos temas Hive, escritos à mão no protótipo. Não capturei uma linha selecionada nesses temas.</li>
<li>As ligaduras de código, que hoje vêm da Hive Mono, não foram conferidas na Geist Mono.</li>
<li>A paleta para daltônicos do git e do diff (28.6) não foi redesenhada para Hive Dark e Hive Light.</li>
<li>Divisões de terminal, tela cheia e painel direito fechado não foram capturados com o painel embutido.</li>
<li>Numa árvore mais estreita que 264 px, o tempo pode sair da linha junto com o contexto. Não testei outras larguras.</li>
</ul>
</div>
<script>(function(){{var r=document.getElementById("d");if(!r)return;r.addEventListener("click",function(e){{var b=e.target.closest("[data-d-toggle]");if(!b)return;var t=r.querySelector(b.getAttribute("data-d-toggle"));if(t)t.classList.toggle(b.getAttribute("data-d-class"));}});}})();</script>'''
