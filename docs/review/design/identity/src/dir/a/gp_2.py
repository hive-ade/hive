from gp_lib import *

STATES = [
 ("working", "Trabalhando", "working", "Parede fraca com um traço que dá a volta", "o traço percorre a célula em 2,4 s"),
 ("with_subagents", "Com subagentes", "running subagents", "Célula com três pontos dentro", "parado"),
 ("waiting_permission", "Pede permissão", "waiting for permission", "Célula cheia, em âmbar, com uma fechadura recortada", "surge em 260 ms, uma vez"),
 ("waiting_plan", "Plano para aprovar", "waiting for plan approval", "Célula cheia, em âmbar, com duas linhas recortadas", "surge em 260 ms, uma vez"),
 ("waiting_answer", "Fez uma pergunta", "waiting for your answer", "Célula cheia, em âmbar, com uma interrogação recortada", "surge em 260 ms, uma vez"),
 ("waiting_you", "Esperando você", "waiting for you", "Parede da célula com um ponto no centro", "surge em 180 ms"),
 ("error", "Erro", "error", "Célula com um ×", "surge em 180 ms"),
 ("idle", "Ocioso", "idle", "Célula vazia com um visto", "nenhum"),
 ("ended", "Encerrado", "ended", "Célula preenchida, apagada", "nenhum"),
]
LBL = {"waiting_permission": "lblw", "waiting_plan": "lblw", "waiting_answer": "lblw", "error": "lble"}
TITLES = {"working": "Fix the login redirect on Safari", "with_subagents": "Audit the session module", "waiting_permission": "Rate-limit the login endpoint", "waiting_plan": "Migrate coupons to the new schema",
          "waiting_answer": "Checkout: coupon field", "waiting_you": "Write the release notes", "error": "Refactor the payments client", "idle": "Claude", "ended": "Claude"}
META = {"working": "9m · Updating the test", "with_subagents": "1m · 3 subagents", "waiting_permission": "3m", "waiting_plan": "1m", "waiting_answer": "12s", "waiting_you": "4m", "error": "2m · exit 1", "idle": "11m", "ended": "1h"}
BR = ph("GitBranch")

def agrow(s, sel=False, hov=False):
    _, _, en, _, _ = next(x for x in STATES if x[0] == s)
    cls = LBL.get(s, "")
    return (f'<div class="trow ag{" hov" if hov else ""}"{" data-sel" if sel else ""}>{st(s)}<div><div class="t">{TITLES[s]}</div>'
            f'<div class="s"><span class="{cls}">{en}</span><span class="m">{META[s]}</span></div></div></div>')
def tree():
    return f'''<div class="tree">
<div class="trow proj">{ph("Folder")}<span>shop</span></div>
<div class="trow wt">{BR}<span class="name">main</span><span class="health"><span class="add">+44</span><span class="del">−7</span></span></div>
{agrow("with_subagents")}
<div class="trow sub">{st("working", 11)}<span>Explore</span><span style="color:var(--text-3)">Searching useSession</span></div>
<div class="trow sub">{st("waiting_permission", 11)}<span>general-purpose</span><span style="color:var(--text-3)">bun test src/auth</span></div>
<div class="trow wt" data-sel>{BR}<span class="name">fix-login</span><span class="health">↑3 ↓1 <span class="add">+4</span><span class="del">−1</span></span></div>
{agrow("waiting_permission", sel=True)}
{agrow("working")}
<div class="trow wt">{BR}<span class="name">feat-checkout-coupon-codes-v2</span><span class="health">↑1 <span class="add">+48</span><span class="del">−2</span></span></div>
{agrow("waiting_plan")}{agrow("waiting_answer")}{agrow("waiting_you", hov=True)}
<div class="trow proj">{ph("Folder")}<span>api</span></div>
<div class="trow wt">{BR}<span class="name">refactor-payments</span><span class="health">↓2 <span class="add">+24</span><span class="del">−49</span></span></div>
{agrow("error")}{agrow("idle")}{agrow("ended")}
</div>'''
def chrome_strip():
    return f'''<div class="titlebar"><span class="lights"><i></i><i></i><i></i></span><span style="color:var(--text-2);display:flex">{mark(16)}</span><span>Hive</span><span class="grow"></span><span class="bellw" title="2 pending">{ph("Bell", "regular", 16)}<span class="count">2</span></span></div>
<div class="tabs"><div class="tab">{st("waiting_permission")}<span>Rate-limit the login endpoint</span></div><div class="tab" data-on>{st("working")}<span>Fix the login redirect on Safari</span><span class="x">×</span></div><div class="tab">{st("error")}<span>Refactor the payments client</span></div><div class="tab">{ph("Terminal")}<span class="name">zsh</span></div></div>
<div style="height:38px;background:var(--bg)"></div>
<div class="statusbar"><span class="dot"></span><span>WSL: Ubuntu <span style="color:var(--text-3)">connected</span></span><span class="grow"></span><span class="mono">v0.37.1</span></div>'''
def menubars():
    def bar(kind, cls):
        calm = f'<span class="mb-x" title="calmo">{mark(16, "currentColor")}</span>'
        need = f'<span class="mb-x mbi" title="2 precisam de você" style="--amber:#f4b93c;--amber-edge:#9c5e00;--amber-ink:#1a1606">{st("waiting_permission", 16)}2</span>'
        err = f'<span class="mb-x mbi" title="erro" style="color:{"#a30038" if cls == "light" else "#ff8598"}"><svg viewBox="0 0 16 16" width="16" height="16" fill="none">{G["error"]}</svg>1</span>'
        x = {"calm": calm, "need": need, "err": err}[kind]
        return f'<div class="menubar {cls}"><span class="mb-left"><span>Hive</span><span>File</span><span>Edit</span><span>View</span></span>{x}<span class="mb-clock">Dom. 20 de dez. 21:04</span></div>'
    rows = "".join(f'<tr><td>{lab}</td><td>{bar(k, "light")}</td><td>{bar(k, "dark")}</td></tr>' for k, lab in (("calm", "Calmo: o logo, na cor do sistema"), ("need", "Alguém precisa de você: a célula cheia e o número"), ("err", "Erro: a célula com × e o número")))
    return f'<div class="tablewrap"><table><tr><th>Barra de menus (16 px)</th><th>Barra clara</th><th>Barra escura</th></tr>{rows}</table></div>'

WROW = ["GitBranch", "Bell", "Folder", "Terminal", "X", "Copy", "Trash", "ArrowsClockwise"]
def s5():
    weights = "".join(f'<tr><td>{lab}</td><td><span class="rowflex" style="gap:14px;color:var(--text-2)">' + "".join(ph(n, w, 14) for n in WROW) + f'</span></td><td>{note}</td></tr>'
                      for w, lab, note in (("light", "Phosphor light", "Fino demais a 14 px sobre o fundo escuro: some ao lado das células."), ("regular", "Phosphor regular", "<b>Fica.</b> Quieto e legível; é o peso de hoje, custo zero."), ("duotone", "Phosphor duotone", "O segundo tom disputa atenção com os estados. Fora.")))
    return f'''<h3>Forma e ícones</h3>
<p class="sub">O hexágono existe em dois lugares e só neles: nos <b>estados dos agentes</b> (a célula) e no <b>logo</b>. Contador, marcadores, botões, ícones e fundos são formas comuns. Um motivo repetido em todo canto é o que faz uma interface parecer fantasia. Para ser exato: o hexágono como logo e o favo como padrão são território ocupado (seção 1.3). O que esta direção usa é outra coisa: uma célula de 14 px como sinal do estado de um agente. Esse uso não vimos em nenhum concorrente, mas a forma em si não é só do Hive.</p>
{seg("#a-shape")}
<div class="pair" id="a-shape" data-mode="dark">
<div class="spec pad"><p class="cap">Cantos (raio em px)</p>
<div class="radii"><div style="border-top-left-radius:4px">4 · selos</div><div style="border-top-left-radius:6px">6 · controles</div><div style="border-top-left-radius:8px">8 · menus, diálogos</div></div>
<p class="cap" style="margin-top:18px">Seleção: preenchimento quieto + trilho neutro de 2 px</p>
<div class="tree" style="border-radius:8px;border:1px solid var(--border-subtle)"><div class="trow wt" style="padding-left:12px">{BR}<span class="name">main</span></div><div class="trow wt" data-sel style="padding-left:12px">{BR}<span class="name">fix-login</span><span class="health">↑3 ↓1</span></div><div class="trow wt hov" style="padding-left:12px">{BR}<span class="name">feat-checkout</span></div></div>
<p class="cap" style="margin-top:18px">Abas: a ativa encosta no painel, sem cor de destaque</p>
<div style="border-radius:8px;overflow:hidden;border:1px solid var(--border-subtle)"><div class="tabs"><div class="tab">{st("idle")}<span>Claude</span></div><div class="tab" data-on>{st("working")}<span>Fix the login redirect</span><span class="x">×</span></div><div class="tab">{ph("Terminal")}<span class="name">zsh</span></div></div><div style="height:26px;background:var(--bg)"></div></div>
</div>
<div class="spec pad"><p class="cap">Linhas e sombra</p>
<p style="color:var(--text-2);margin-bottom:10px">As linhas finas de hoje ficam, no tom da própria paleta e mais fracas que as superfícies que dividem. Sombra só no que flutua (menu, diálogo, aviso): uma sombra neutra. Sem degradê, sem brilho, sem vidro.</p>
<div class="rowflex" style="gap:16px;align-items:flex-start"><div class="pop" style="width:150px"><div class="it on">{ph("Terminal")}New terminal</div><div class="it">{ph("Play")}Run: test</div></div>
<div style="flex:1;min-width:150px;border:1px solid var(--border);border-radius:8px;overflow:hidden"><div style="padding:8px 10px;background:var(--panel);border-bottom:1px solid var(--border-subtle)">painel</div><div style="padding:8px 10px;background:var(--bar);border-bottom:1px solid var(--border-subtle)">barra</div><div style="padding:8px 10px">fundo</div></div></div>
<p class="cap" style="margin-top:18px">Densidade: as alturas de linha de hoje, intactas</p>
<p class="mono" style="font-size:11.5px;color:var(--text-2)">projeto 26 · worktree 24 · agente 2 linhas · subagente 18 · aba 34 · status 24</p>
<p class="cap" style="margin-top:18px">Foco do teclado: anel neutro de 2 px, com respiro</p>
<div class="rowflex"><span class="btn sec foc">Cancel</span><span class="btn pri foc">Create worktree</span><span class="inp foc" style="width:130px">fix-login</span></div>
</div></div>

<h4>Ícones</h4>
<p>O <b>Phosphor fica</b> para todos os 99 ícones que o app usa hoje, no peso <i>regular</i>. Os únicos desenhos novos são as <b>nove células de estado</b> (seção seguinte): grade de 16 px, traço de 1,5 px, pontas e cantos redondos. A primeira versão desta direção propunha mais 14 ícones próprios (agente, worktree, ajustes…); saíram: não apareciam nas telas e não mudavam quem o Hive parece ser.</p>
<div class="spec pad" data-mode="dark" style="margin-bottom:14px"><div class="tablewrap" style="background:transparent;border:0"><table class="phw" style="color:var(--text-2)"><tr><th>Peso</th><th>A 14 px, sobre o painel</th><th>Leitura</th></tr>{weights}
<tr><td>Células (para comparar)</td><td><span class="rowflex" style="gap:14px">{"".join(st(s[0]) for s in STATES)}</span></td><td>Mais pesadas de propósito: o estado fala mais alto que a moldura (P1).</td></tr></table></div></div>
<p class="small">Ícones de arquivo e pasta da árvore de arquivos seguem como hoje (<code>@react-symbols/icons</code>). Nas imagens do app, só as células de estado e o logo da barra de título foram trocados.</p>
'''

def s6():
    legend = "".join(f'<tr><td><span class="rowflex" style="gap:12px">{st(k, 28)}{st(k, 14)}{st(k, 11)}</span></td><td class="nocolor"><span class="rowflex" style="gap:12px">{st(k, 28)}{st(k, 14)}</span></td><td><b style="color:var(--text)">{pt}</b><br><span class="mono" style="font-size:11.5px">{en}</span></td><td>{shape}</td><td>{mv}</td></tr>' for k, pt, en, shape, mv in STATES)
    return f'''<h3>Estados dos agentes</h3>
<p class="sub">Tudo aqui é vivo (HTML e SVG de verdade, não imagem). Um agente é uma célula; o estado é o que acontece com ela. A família separa por <b>forma</b> antes da cor: parede tracejada, parede cheia, célula preenchida, e o sinal de dentro.</p>
{seg("#a-states")}
<div id="a-states" data-mode="dark">
<div class="spec pad"><div class="tablewrap" style="background:transparent;border:0"><table style="color:var(--text-2)">
<tr><th>28 · 14 · 11 px</th><th>Sem cor</th><th>Estado</th><th>Forma</th><th>Movimento</th></tr>{legend}</table></div></div>
<div class="pair" style="margin-top:14px">
<div><p class="lab">Na árvore (com subagentes a 11 px, seleção e ponteiro)</p><div class="spec" style="max-width:360px">{tree()}</div></div>
<div><p class="lab">Na barra de título, nas abas e na barra de status</p><div class="spec">{chrome_strip()}</div>
<p class="small" style="margin-top:8px">O sino de pendências é o de hoje; o número fica num selo redondo, em âmbar, porque conta quem espera por você. A barra de status não muda.</p>
<p class="lab" style="margin-top:16px">A chegada de um pedido</p>
<div class="spec pad go" id="a-arrive"><div class="demo-move"><span class="arr" style="display:inline-flex">{st("waiting_permission", 28)}</span><div><div style="color:var(--text)">Rate-limit the login endpoint</div><div class="lblw" style="font-size:12px">waiting for permission</div></div></div></div>
<p style="margin-top:8px"><button class="replay" type="button" onclick="var e=document.getElementById('a-arrive');e.classList.remove('go');void e.offsetWidth;e.classList.add('go')">Repetir a chegada</button> <span class="small">A célula surge em 260 ms, uma vez, e fica parada. Sem pulso e sem brilho: quem chama não fica piscando.</span></p></div>
</div></div>

<h4>Fora da janela</h4>
{menubars()}
<p class="small">Hoje o ícone da barra de menus só muda de cor. Aqui ele usa a mesma célula de estado da árvore, então também se lê sem cor. A célula colorida leva uma borda âmbar escura para se sustentar na barra clara e na escura.</p>
<div class="pair"><div class="wall"><div class="note-card"><span class="app">{mark(24)}</span><div><b>fix-login needs your permission</b>Rate-limit the login endpoint<br><small>Bash: bun test src/auth</small></div><small>now</small></div></div>
<div class="wall dk"><div class="note-card dk"><span class="app">{mark(24)}</span><div><b>feat-checkout is waiting for you</b>Checkout: coupon field<br><small>Finished after 4m</small></div><small>now</small></div></div></div>
<p class="small">Maquete estática de uma notificação do macOS (o sistema desenha o cartão; do Hive são o ícone e o texto). O ícone é o Anel, a sua escolha provisória na seção Logo.</p>
<div class="note"><p><b>Honestidade sobre os limites.</b> (1) "Com subagentes" são três pontos dentro da célula: a 14 px nada mais fino se lê. (2) Os três recortes em âmbar (fechadura, linhas, interrogação) só se separam na imagem ampliada. Em tamanho real, a 14 px, viram um borrão escuro dentro do hexágono, e a 11 px (linhas de subagente) não se leem: quem separa os três é o texto ao lado, como hoje. São pictogramas dentro de uma forma, a mesma ideia de "um conceito em cada elemento" que derrubou a Direção C, em miniatura. A seção 6 redesenha as células sem pictogramas. (3) No tema claro, "esperando você" (laranja) e "erro" (carmim) se separam por claridade e pela forma (ponto × cruz).</p></div>
'''

def s7():
    rows = [
     ("Fundo de botão, linha e aba ao passar o ponteiro", "120 ms", "ease-out", "Só a cor de fundo. Nada se desloca."),
     ("Botão pressionado", "120 ms", "ease-out", "Encolhe para 98%: resposta ao toque."),
     ("Menu e seletor abrindo", "160 ms", "saída suave", "Opacidade e 4 px a partir de quem abriu. Fechar: 100 ms."),
     ("Diálogo e paleta de comandos", "200 ms", "saída suave", "Opacidade e escala de 98% a 100%. Fechar: 140 ms."),
     ("Painel lateral abrindo e fechando", "240 ms", "saída suave", "A largura. É o movimento mais longo do app."),
     ("Aviso (toast)", "200 ms", "saída suave", "Sobe 8 px e aparece. Sai em 160 ms."),
     ("Caixa de marcar", "120 ms", "ease-out", "O visto cresce."),
     ("Troca de estado de um agente", "180 ms", "ease-out", "A célula nova surge sobre a antiga (opacidade)."),
     ("Chegada de \"precisa de você\"", "260 ms, uma vez", "saída suave", "A célula cheia surge (opacidade e escala de 70% a 100%) e para."),
     ("Trabalhando", "2,4 s por volta", "linear", "O traço percorre a parede enquanto o agente trabalha. É o único movimento contínuo, e ele quer dizer algo."),
    ]
    t = "".join(f"<tr><td>{a}</td><td class='n'>{b}</td><td>{c}</td><td>{d}</td></tr>" for a, b, c, d in rows)
    return f'''<h3>Movimento</h3>
<p class="sub">Pouco e curto. O que você faz responde depressa (120 a 240 ms, sempre desacelerando no fim). Uma chamada para você chega uma vez e fica parada. Só "trabalhando" se move sem parar.</p>
<div class="tablewrap motion"><table><tr><th>O quê</th><th class="n">Duração</th><th>Curva</th><th>Como</th></tr>{t}</table></div>
<p class="small">"Saída suave" é a curva <code>cubic-bezier(.2,.7,.2,1)</code>: sai rápido e pousa devagar. Passe o ponteiro e clique nos botões da seção Componentes para sentir os 120 ms.</p>
<div class="grid g3">
<div class="card"><h4>O que se move</h4><p>Uma mudança de estado de um agente e a resposta a um gesto seu. Só isso.</p></div>
<div class="card"><h4>O que nunca se move</h4><p>Nada gira, pulsa ou brilha por enfeite. Sem quique, sem brilho correndo em "carregando", sem texto do terminal animado. A célula cheia não pisca depois de chegar.</p></div>
<div class="card"><h4>Movimento reduzido e janela em segundo plano</h4><p>Com "reduzir movimento" ligado no sistema, tudo troca na hora e o traço de "trabalhando" fica parado (continua tracejado, então ainda se lê pela forma). Com a janela em segundo plano, as animações pausam.</p></div>
</div>
'''
