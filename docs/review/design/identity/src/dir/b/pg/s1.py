from common import *
import html as H
def header():
    from s3 import titlebar, tabs, ALL8
    HERO = titlebar(ALL8, 3) + tabs([("waiting_permission", "Rate-limit the login endpoint"), ("working", "Fix the login redirect on Safari"), ("waiting_you", "Checkout: coupon field"), ("with_subagents", "Split the cart reducer"), (None, "zsh")])
    return f'''<header class="dirhead"><span class="letter">B</span><div><span class="num">4B</span><h2>Sinal</h2><p class="sub">A interface não tem cor de destaque. A cor fica para o estado dos agentes.</p></div></header>
<p class="rule-b">Se tem cor, é o estado de um agente. <em>Se é âmbar, é a sua vez.</em></p>
<div class="spec b-top" data-mode="dark">{HERO}</div>
<div class="glance">
<div><h4>Em uma olhada</h4><ul>
<li><b>Sem cor de destaque.</b> Botão principal, foco e seleção usam a cor do texto: branco no tema escuro, preto no claro.</li>
<li><b>Cor só quer dizer estado de agente.</b> No Git, no diff e no código a cor continua, mais baixa, porque é conteúdo.</li>
<li><b>Cada estado tem uma forma própria</b>, além da cor: losango, disco, quadrado, anel, círculo, traço. Dá para ler sem distinguir as cores.</li>
<li><b>Duas peças novas, e só duas.</b> Uma fileira com o estado de cada agente, no centro vazio da barra de título. E uma linha de 2 px em cima da aba de um agente que chama você (âmbar ou laranja) ou que falhou (vermelho). As outras abas não têm linha.</li>
<li><b>O resto fica como está:</b> layout, atalhos, densidade, ícones, fonte do terminal. Entra uma fonte nova na interface. Custo ≈ 24 pontos nos passes 33.3–33.9.</li>
</ul></div>
<div><h4>Em que princípios se apoia</h4>
<p><b>P1, a atenção é o produto</b>, e <b>P2, os estados são a assinatura</b>: sem cor na interface, o que tem cor na tela é um agente. E <b>P3, âmbar é você</b>, levado a sério: âmbar não aparece em mais nada, nem no Git.</p>
<h4>O que se vê no primeiro segundo</h4>
<p>Uma janela neutra e dois ou três pontos de cor com formas diferentes. São os agentes. O losango âmbar é o que espera por você.</p></div>
</div>
<div class="note"><p><b>Com quem se parece, sem rodeios.</b> Fundo quase preto com linhas finas lembra o Linear. Interface em preto e branco lembra o Codex e o ChatGPT. O que a separa deles: não é um chat; a cor é reservada ao estado dos agentes; cada estado tem forma própria (nenhuma ferramenta parecida separa os seis estados hoje); e a fileira de estados na barra de título. Sem essas peças, sobra um app escuro e neutro como muitos. É uma direção discreta de propósito.</p></div>'''

SCENES = [
 ("states-window", "Os nove estados numa janela: 9 agentes, um em cada estado, em 5 worktrees. Na barra de título, os 9 de uma vez; à esquerda do traço, os 5 que pedem você (quatro esperam e um falhou). O número fica só no sino.", "Os estados dos agentes"),
 ("diff", "Diff. Verde e vermelho continuam; o azul marca o que mudou. Âmbar não aparece.", "Diff"),
 ("settings", "Configurações. O seletor ainda diz One Dark: o tema novo está aplicado por cima do app de hoje.", "Configurações"),
 ("switcher", "Troca de espaço. Foco: anel de 2 px na cor do texto. Seleção: preenchimento neutro e uma linha de 1 px à esquerda.", "Troca de espaço"),
 ("empty", "Janela vazia: uma linha e uma ação.", "Janela vazia"),
 ("dialog", "Diálogo: borda de 1 px bem visível e sombra curta. Botão principal em preto e branco.", "Diálogo: nova worktree"),
 ("palette", "Paleta de comandos.", "Paleta de comandos"),
 ("menu", "Menu de contexto e aviso.", "Menu de contexto e aviso"),
]
def telas():
    grid = "\n".join(ba(s, c, a) for s, c, a in SCENES)
    def crop(scene, who, cap, w):
        return f'<figure><figcaption>{cap}</figcaption><img src="img/{who}/{scene}-dark.webp" data-src-dark="img/{who}/{scene}-dark.webp" data-src-light="img/{who}/{scene}-light.webp" alt="{cap}" width="{w}" loading="lazy"></figure>'
    return f'''<h3>Telas</h3>
<p>As telas abaixo são o app de verdade (o front-end com dados de exemplo), com o tema, a fonte, os ícones de estado e as duas peças novas aplicados por cima. Não são desenhos. Arraste a barra para comparar com hoje.</p>
<div class="toolbar"><span class="lbl">Aparência das telas</span>{seg("#b-shots")}</div>
<div id="b-shots" data-mode="dark">
{ba("main", "Janela principal, três agentes. No centro da barra de título: permissão, sua vez, e depois do traço o que está trabalhando. Na aba do agente que pede permissão, a linha âmbar. A aba ativa não tem linha: é a que tem a cor do painel.", "Janela principal", 34)}
<div class="crops">
{crop("states", "today", "Hoje · nove agentes, um em cada estado · tamanho real", 264)}
{crop("states", "b", "Direção B · os mesmos nove · tamanho real", 264)}
<div style="flex:1;min-width:320px;max-width:60ch"><h4 style="margin-top:0">O que mudou na árvore</h4>
<ul class="small"><li>Os ícones de estado: cada um com a sua forma.</li><li>O estado que espera por você vai em negrito e na cor. Os outros ficam em cinza.</li><li>Os números da direita (<code>ctx 23%</code>, o tempo) nunca são cortados; quem encolhe é o texto do meio.</li><li>Seleção: preenchimento neutro e uma linha de 1 px à esquerda, na cor do texto.</li><li>O sinal de verificação em andamento, ao lado da worktree, deixa de ser amarelo e vira azul: amarelo é só para o que espera por você.</li><li>Nomes, tamanhos e alturas de linha: iguais aos de hoje.</li></ul></div>
</div>
<div class="crops">
{crop("main-tabs", "today", "Abas hoje", 900)}
{crop("main-tabs", "b", "Abas na Direção B: linha só na aba de quem chama você", 900)}
</div>
<div class="grid g2">
{grid}
</div>
</div>'''

def tema():
    def block(name, v, t, mode):
        bg = v["--bg"]
        surf = "".join(sw(n, v[k]) for n, k in [("fundo", "--bg"), ("painel", "--panel"), ("barra", "--bar"), ("hover", "--hover"), ("selecionado", "--selected"), ("borda", "--border"), ("borda do que flutua", "--tree-line")])
        text = "".join(sw(n, v[k], bg) for n, k in [("texto", "--text"), ("texto 2", "--text-2"), ("texto 3", "--text-3")]) + sw("texto 4", v["--text-4"], bg, " · só desabilitado")
        ink = "".join([sw("botão principal", v["--accent"], bg), sw("texto do botão", v["--on-accent"], v["--accent"]), sw("foco, 2 px", v["--focus"], bg)])
        states = "".join(sw(n, v["--state-" + k], bg) for n, k in [("permissão, plano, pergunta", "permission"), ("sua vez", "you"), ("erro", "error"), ("trabalhando", "working"), ("subagentes", "subagents"), ("ocioso", "idle"), ("encerrado", "ended")])
        git = "".join(sw(n, v[k], bg) for n, k in [("adicionado", "--git-added"), ("modificado", "--git-modified"), ("removido", "--git-deleted"), ("renomeado", "--git-renamed")])
        syn = "".join(sw(k, v["--syn-" + k], bg) for k in ["plain", "keyword", "function", "string", "type", "constant", "name", "operator", "comment"])
        ansi = "".join(sw(k, t[k], t["background"]) for k in ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"] if not (k == "black" and mode == "dark"))
        return f'''<div><h4>{name}</h4>
<div class="kicker">Superfícies</div><div class="swatches">{surf}</div>
<div class="kicker">Texto (contraste sobre o fundo)</div><div class="swatches">{text}</div>
<div class="kicker">No lugar da cor de destaque</div><div class="swatches">{ink}</div>
<div class="kicker">Estados dos agentes</div><div class="swatches">{states}</div>
<div class="kicker">Git e diff</div><div class="swatches">{git}</div>
<div class="kicker">Sintaxe</div><div class="swatches">{syn}</div>
<div class="kicker">Terminal (ANSI)</div><div class="swatches">{ansi}</div></div>'''
    tables = (D / "contrast.html").read_text()
    def a(c, s, b=False): return f'<span style="color:var(--t-{c}){";font-weight:700" if b else ""}">{H.escape(s)}</span>'
    term = "".join([
        a("blue", "~/projects/shop/.claude/worktrees/fix-login"), " ", a("magenta", "fix-login"), " ", a("green", "❯"), " claude\n\n",
        a("green", "●"), " The session cookie is set with ", a("cyan", "SameSite=Strict"), ", so Safari drops it on the\n  cross-site redirect. I'll relax it and keep it secure.\n\n",
        a("green", "●"), " ", a("foreground", "Update", True), "(", a("blue", "src/auth/session.ts"), ")\n",
        a("brightBlack", "  ⎿  Updated with 3 additions and 1 removal"), "\n",
        a("brightBlack", "     42 "), a("red", "-    sameSite: \"strict\","), "\n", a("brightBlack", "     42 "), a("green", "+    sameSite: \"lax\","), "\n", a("brightBlack", "     43 "), a("green", "+    secure: opts.secure ?? true,"), "\n\n",
        a("green", "●"), " ", a("foreground", "Bash", True), "(bun test src/auth)\n", a("brightBlack", "  ⎿  "), a("green", "✓ 12 pass"), "   ", a("red", "✗ 1 fail"), "   ", a("blue", "session.test.ts:88"), "\n     ", a("red", "error:"), " expected \"lax\" to be \"strict\"\n     ", a("yellow", "warn:"), " 2 snapshots are obsolete  ", a("brightBlack", "bun 1.3 [1.42s]"), "\n\n",
        a("magenta", "✻ Updating the test…"), a("brightBlack", " (42s · ↓ 3.1k tokens · esc to interrupt)"), "\n"])
    def s(c, x): return f'<span style="color:var(--syn-{c})">{H.escape(x)}</span>'
    code = "".join([
        s("comment", "// Creates the session and saves it in the store"), "\n",
        s("keyword", "export function "), s("function", "createSession"), "(", s("name", "user"), ": ", s("type", "User"), ", ", s("name", "opts"), ": ", s("type", "SessionOptions"), ") {\n",
        "  ", s("keyword", "const "), s("name", "ttl"), s("operator", " = "), s("name", "opts"), ".", s("name", "rememberMe"), s("operator", " ? "), s("constant", "REMEMBER_ME_TTL"), s("operator", " : "), s("constant", "SESSION_TTL"), ";\n",
        "  ", s("keyword", "const "), s("name", "cookie"), s("operator", " = "), s("function", "serialize"), "(", s("name", "token"), ", { ", s("name", "sameSite"), ": ", s("string", "\"lax\""), ", ", s("name", "maxAge"), ": ", s("constant", "3600"), " });\n",
        "  ", s("keyword", "return "), s("name", "store"), ".", s("function", "set"), "(", s("name", "user"), ".", s("name", "id"), ", { ", s("name", "ttl"), ", ", s("name", "createdAt"), ": ", s("type", "Date"), ".", s("function", "now"), "() });\n}\n"])
    return f'''<h3>Tema</h3>
<p>O par padrão: <b>Hive Dark</b> e <b>Hive Light</b>. Cinzas neutros, com um mínimo de azul para não parecerem marrons ao lado do texto branco. As cores de estado são a única cor viva, e ficam longe umas das outras em matiz e em claridade, para continuarem diferentes para quem não distingue vermelho de verde.</p>
<div class="pal">{block("Hive Dark", DV, DT, "dark")}{block("Hive Light", LV, LT, "light")}</div>
<div class="cols"><div>
<h4>Onde entra a cor do texto no lugar da cor de destaque</h4>
<p class="small">O app tem uma variável de cor de destaque (<code>--accent</code>). Neste tema ela vale a cor do texto. Conferido nas telas: o <b>botão principal</b> (fundo branco e texto preto no escuro; o inverso no claro), o <b>anel de foco</b> de 2 px, a <b>linha de seleção</b> na árvore e na lateral do painel, a <b>marca de item escolhido</b> nas listas, o <b>marcador de arrastar aba</b> e as <b>caixas de seleção</b>. Links são sublinhados, na cor do texto.</p>
<h4>O que continua com cor</h4>
<p class="small">Os estados dos agentes. O Git e o diff: verde, vermelho, azul para “modificado” e verde-água para “renomeado” (o amarelo saiu daqui). A sintaxe e o terminal, com menos saturação que o One Dark, para o texto colorido do terminal não disputar com os ícones de estado.</p>
</div><div>
<h4>Contraste e daltonismo</h4>
<p class="small"><b>0 pares reprovados</b> na ferramenta de contraste (hoje, One Dark e One Light reprovam 72). Texto ≥ 4.5:1 em toda superfície; cada cor de estado ≥ 4.5:1 também como texto; cada cor do terminal ≥ 4.5:1 no fundo. Menor distância entre dois estados com daltonismo simulado: 7.5 no escuro (hoje: 1.7). No claro, permissão e erro ficam próximos para quem tem deuteranopia (2.8): ali quem separa os dois é a forma, losango contra quadrado.</p>
<p class="small"><b>Um preço no tema claro:</b> âmbar com 4.5:1 sobre branco vira ocre. O ícone continua legível, mas chama menos. Saída possível no passe 33.3: uma segunda cor só para o preenchimento do ícone (3:1), com o texto em ocre.</p>
</div></div>
<details class="tables"><summary>Tabelas de contraste e de daltonismo (0 pares reprovados)</summary>{tables}</details>
<div class="toolbar"><span class="lbl">Terminal e código, ao vivo</span>{seg("#b-termcode")}</div>
<div id="b-termcode" data-mode="dark" class="spec bench c2">
<div><div class="cellcap"><span class="eyebrow">Terminal, Hive Mono 13 px (a fonte de hoje)</span><span class="eyebrow">16 cores ANSI</span></div><pre class="term">{term}</pre></div>
<div><div class="cellcap"><span class="eyebrow">Editor, session.ts</span><span class="eyebrow">sintaxe</span></div><pre class="code">{code}</pre></div>
</div>'''
