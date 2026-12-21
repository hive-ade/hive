#!/usr/bin/env python3
"""Sections 0 (summary), 5 (comparison, the decisions each direction moves, the recommendation), the closing of
section 6 (R: what it moves, its cost, its test) and 7 (questions).
Facts that come from the directions' own reports (costs, checks, measured numbers) are in end.json."""
import json, sys
from pathlib import Path
SRC = Path(__file__).resolve().parent
IMG = SRC.parent / "identity" / "img"
sys.path.insert(0, str(SRC))
from end_data import C   # the facts and the director's texts
STATUS = sys.argv[1] if len(sys.argv) > 1 else "ok"
D, R = C["d"], C["r"]

def dots(n): return '<span class="score" aria-label="' + str(n) + ' de 5">' + "".join(f'<i class="{"on" if i < n else ""}"></i>' for i in range(5)) + "</span>"
NAMES = {"today": "Hoje", "a": "A · Favo", "b": "B · Sinal", "d": "D · Moderna", "r": "Recomendada"}
ROWS = [
 ("Força da identidade", "Alguém reconhece o Hive numa captura de tela pequena?",
  (3, "Pelas células dos estados. Mas a janela é a de hoje, mais escura: sem um agente esperando, é o mesmo app com outra tinta."),
  (4, "Pela moldura sem cor nenhuma, pela fileira de estados no alto da janela e pelas silhuetas."),
  (2, "Sozinha, é o modelo pronto: grafite, linhas finas, Inter, botão branco. Diálogos, menus, avisos e ajustes só trocam de pele."),
  (R["identity"][0], R["identity"][1])),
 ("Originalidade em relação ao Zed", "Quanto sobra do Zed",
  (3, "Saem a paleta, a letra da interface e os ícones de estado. Ficam barras, abas e painéis com a mesma construção."),
  (4, "Sai também o azul de destaque, e a barra de título ganha conteúdo. A construção dos painéis fica."),
  (4, "Muda a construção, não só a tinta: painel recuado, cantos, hierarquia da barra lateral. Mas troca o Zed por outro parente (Linear, Cursor)."),
  (R["zed"][0], R["zed"][1])),
 ("Leitura do terminal e do código", "O que você olha o dia inteiro",
  (5, "Fundo neutro, texto a 14,9:1, nada colorido em volta. A letra do terminal não muda."),
  (5, "Fundo neutro quase preto, o maior contraste das três. A letra do terminal não muda."),
  (5, "Fundo neutro na luminosidade a que você está acostumado. Propõe trocar a letra do terminal (Geist Mono); isso é opcional."),
  (R["reading"][0], R["reading"][1])),
 ("Estados numa olhada", "Trabalhando, parado, precisa de você, erro, encerrado: a 14 e a 11 px, sem depender da cor",
  (3, "Nenhum par abaixo do piso de contraste. Mas os sinais dentro das células viram um borrão a 14 px, e a leitura depende de sete cores."),
  (4, "As silhuetas são as mais diferentes entre si. A letra estreita pesa em tamanhos pequenos, e no tema claro o âmbar vira ocre."),
  (4, "Os grupos se leem bem: as formas são grandes. Mas permissão, plano e pergunta são o mesmo disco: numa aba não dá para saber qual é."),
  (R["states"][0], R["states"][1])),
 ("“Parece feito por IA?”", "As duas metades do teste da seção 2",
  (0, C["a"].get("ai", "Excesso em miniatura: um desenho dentro de cada célula. Sem modelo pronto.")),
  (0, C["b"].get("ai", "Passa nas duas metades, com ressalvas: é fria.")),
  (0, D.get("ai", "Falha na segunda metade: é o modelo pronto. Fica na página como a opção “só contenção”.")),
  (0, R["ai"])),
 ("Custo", "Pontos de identidade somados às passadas 33.3 a 33.9", (0, C["a"]["cost"]), (0, C["b"]["cost"]), (0, D["cost"]), (0, R["cost"])),
 ("Risco", "O que pode dar errado",
  (0, "Baixo. Você olhar e achar que é “o mesmo app com outra tinta”: a planta da janela ainda lembra o Zed."),
  (0, "Médio. Ficar frio, ou lembrar o Linear e o Codex."),
  (0, "Médio. Ninguém reconhecer o Hive: é a cara de quase todo app novo."),
  (0, R["risk"])),
]
def table():
    out = '<div class="tablewrap"><table class="cmp"><tr><th></th><th>A · Favo</th><th>B · Sinal</th><th>D · Moderna</th><th>Recomendada</th></tr>'
    for name, sub, *cells in ROWS:
        out += f'<tr><td>{name}<br><span class="small" style="font-weight:400">{sub}</span></td>' + "".join(f'<td>{dots(n) + "<br>" if n else ""}{t}</td>' for n, t in cells) + "</tr>"
    return out + "</table></div>"

def same(scene, cap):
    ks = [k for k in ("today", "a", "b", "d", "r") if (IMG / k / f"{scene}-dark.webp").exists()]
    figs = "".join(f'<figure class="shot"><img src="img/{k}/{scene}-dark.webp" data-src-dark="img/{k}/{scene}-dark.webp" data-src-light="img/{k}/{scene}-light.webp" width="1440" height="900" alt="{NAMES[k]}" loading="lazy"><figcaption><b>{NAMES[k]}</b></figcaption></figure>' for k in ks)
    return f'''<div class="toolbar"><span class="lab">{cap}</span><div class="seg" data-target="#cmp-{scene}" data-attr="mode" role="group" aria-label="Tema"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></div></div>
<div class="grid g3" id="cmp-{scene}" data-mode="dark" style="gap:14px">{figs}</div>'''

def trees():
    ks = [k for k in ("today", "a", "b", "d", "r") if (IMG / k / "states-dark.webp").exists()]
    figs = "".join(f'<figure class="strip{" rec" if k == "r" else ""}"><div><img src="img/{k}/states-dark.webp" data-src-dark="img/{k}/states-dark.webp" data-src-light="img/{k}/states-light.webp" alt="{NAMES[k]}: os nove estados na árvore" data-zoom loading="lazy"></div><figcaption><b>{NAMES[k]}</b>{" <span class='approved'>aprovada por você</span>" if k == "r" else ""}</figcaption></figure>' for k in ks)
    return f'''<div class="toolbar"><span class="lab">Os nove estados na árvore, em tamanho real, nas cinco</span><div class="seg" data-target="#cmp-trees" data-attr="mode" role="group" aria-label="Tema"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></div></div>
<div class="strips five" id="cmp-trees" data-mode="dark">{figs}</div>
<p class="small">Cada tira é uma captura do app com os nove estados de verdade: parado, trabalhando, com subagentes, aguardando permissão, aguardando o plano, aguardando resposta, aguardando você, erro e encerrado.</p>'''

# ── the decisions each direction moves (I1): one list ──
Y, N = "muda", "não muda"
def mv(kind, text=""): return f'<td class="{"mv" if kind == Y else "nm"}"><b>{kind}</b>{("<br>" + text) if text else ""}</td>'
MOVES = C["moves"]
def moves():
    out = '<div class="tablewrap"><table class="cmp moves"><tr><th>Decisão ou padrão</th><th>O que diz hoje</th><th>A · Favo</th><th>B · Sinal</th><th>D · Moderna</th><th>Recomendada</th></tr>'
    for m in MOVES:
        out += f'<tr><td><b>{m["id"]}</b><br>{m["name"]}</td><td class="small">{m["today"]}</td>' + "".join(mv(Y if m[k][0] else N, m[k][1]) for k in ("a", "b", "d", "r")) + "</tr>"
    return out + "</table></div>"

COMPARE = f'''<!-- status: {STATUS} -->
<header><span class="num">5 · Comparação e recomendação</span><h2>As três direções lado a lado, e a que eu recomendo</h2>
<p class="sub">Depois dos seus comentários as três ficaram parecidas na cor: todas são neutras. A diferença está na construção da janela, na família de estados, na letra e em quanto cada uma desenha os componentes. A quarta coluna é a recomendada: a Moderna como base, os estados que você aprovou e as abas no estilo do Favo. A seção 6 a mostra peça por peça.</p></header>
{same("main", "A mesma tela: hoje, as três direções e a recomendada")}
{trees()}
{table()}
<p class="small">As bolinhas são a minha leitura, não uma medida. Os números (contraste, custo, largura das letras) vêm das verificações de cada seção.</p>

<h3 id="mudancas">O que cada uma muda nas suas decisões</h3>
<p>Nenhuma decisão do <code>docs/hive.md</code> nem padrão do protótipo foi alterado: isto é uma proposta. Mas escolher uma direção é aceitar as mudanças da coluna dela. A lista é uma só, para as quatro. Os atalhos (#35) não mudam em nenhuma.</p>
{moves()}

{C["recommendation"]}

<h3>As peças são independentes</h3>
<p>Uma direção é um pacote, mas quase tudo nela pode ser trocado sem quebrar o resto. Se você gostar de uma peça de outra direção, dá para levar:</p>
<div class="tablewrap"><table class="cmp"><tr><th>Peça</th><th>A · Favo</th><th>B · Sinal</th><th>D · Moderna</th><th>Recomendada</th></tr>
<tr><td>Construção da janela</td><td>A de hoje: painéis planos, linhas de 1 px</td><td>A de hoje, com cantos retos</td><td>Painel de trabalho recuado, com linha fina e cantos de 10 px</td><td>{R["piece_frame"]}</td></tr>
<tr><td>Família de estados</td><td>Células com um desenho dentro, em sete cores</td><td>Sete silhuetas: losango, disco, quadrado, anel, círculo, traço</td><td>Discos e anéis sem desenho dentro, em três cores</td><td>{R["piece_states"]}</td></tr>
<tr><td>Regra de cor</td><td>{C["a"].get("piece_color", "Âmbar só para quem espera você")}</td><td>Nenhuma cor de destaque; toda cor é de um agente</td><td>Âmbar só quando um agente precisa de você; três cores de estado</td><td>{R["piece_color"]}</td></tr>
<tr><td>Componentes (diálogo, menu, aviso, ajustes, telas vazias)</td><td>Pele nova</td><td>Pele nova</td><td>Pele nova</td><td>{R["piece_components"]}</td></tr>
<tr><td>Letra da interface</td><td>Atkinson Hyperlegible Next</td><td>Instrument Sans, um pouco estreita</td><td>Inter</td><td>{R["piece_type"]}</td></tr>
<tr><td>Peças novas</td><td>Nenhuma</td><td>{C["b"].get("piece_new", "Fileira de estados na barra de título; linha de estado nas abas")}</td><td>Nenhuma</td><td>{R["piece_new"]}</td></tr>
<tr><td>Luminosidade do tema escuro</td><td>Bem escuro (0,21); um passo mais claro está na seção A</td><td>Quase preto</td><td>A de hoje (0,28), de propósito</td><td>A de hoje (0,28)</td></tr>
</table></div>

<h3>O que fica igual em qualquer escolha</h3>
<ul>
  <li>Os atalhos (#35), o que o Hive faz e onde a lógica mora. Nada disso é tocado.</li>
  <li>One Dark e One Light continuam na lista de temas, e os arquivos de tema (28.16) continuam funcionando. A seção 6 mostra a recomendada com eles.</li>
  <li>Os pisos de contraste da 33.19: texto 4,5:1, ícones e anel de foco 3:1, em todas as superfícies. Os temas de hoje ficam abaixo do piso em 72 pares; os das direções, em nenhum.</li>
  <li>O logo: a Opção A (o Anel), com o desenho corrigido da seção 3, serve a todas.</li>
</ul>
'''

# ── the closing of section 6 ──
def cost_table():
    rows = "".join(f"<tr><td class='n'>{p}</td><td>{what}</td><td class='n'>{pts}</td></tr>" for p, what, pts in R["cost_rows"])
    return f'<div class="tablewrap"><table><tr><th>Passada</th><th>O que entra</th><th>Pontos</th></tr>{rows}<tr><td></td><td><b>Soma</b></td><td class="n"><b>{R["cost_sum"]}</b></td></tr></table></div>'
REC_END = f'''<!-- status: {STATUS} -->
<h3 id="r-muda">O que a recomendada muda</h3>
<p>A lista completa, ao lado das outras direções, está na <a href="#mudancas">seção 5</a>. Em resumo:</p>
<ul>{"".join(f"<li><b>{m['id']}</b> · {m['name']}: {m['r'][1]}</li>" for m in MOVES if m["r"][0])}</ul>

<h3 id="r-custo">Quanto custa, somando as peças</h3>
<p>O custo não é “o mesmo da D”. Ele é a soma do que cada parte desta seção estimou, passada por passada. Um ponto é mais ou menos o tamanho de uma tarefa pequena da Etapa 33.</p>
{cost_table()}
<p class="small">{R["cost_note"]}</p>

<h3 id="r-teste">A recomendada no teste “parece feito por IA?”</h3>
<div class="tablewrap"><table class="cmp"><tr><th>Sinal</th><th>Na recomendada</th></tr>
{"".join(f"<tr><td>{a}</td><td>{b}</td></tr>" for a, b in R["ai_rows"])}
</table></div>

<h3 id="r-hoje">Conferido contra o Hive de hoje</h3>
<p>Você apontou, no conserto das abas, que a proposta tinha piorado algo que o Hive de hoje já resolve. Passei então a conferir a combinação contra o app de hoje, ponto por ponto. Esta é a lista, com o que ainda não conferi dito com clareza.</p>
<div class="tablewrap"><table class="cmp"><tr><th>O que o Hive de hoje já faz</th><th>Como faz</th><th>Na recomendada</th></tr>
{"".join(f"<tr><td><b>{a}</b></td><td>{b}</td><td>{c}</td></tr>" for a, b, c in R["today"])}
</table></div>

<h3 id="r-aberto">O que não foi verificado</h3>
<ul>{"".join(f"<li>{x}</li>" for x in R["open"])}</ul>
'''

def q(n, title, body, rec):
    return f'<div class="q"><h3>{n}. {title}</h3>{body}<p class="rec"><b>Eu recomendo:</b> {rec}</p></div>'
QS = C["questions"]
QUESTIONS = f'''<!-- status: {STATUS} -->
<header><span class="num">7 · Perguntas</span><h2>O que você precisa decidir</h2>
<p class="sub">{len(QS)} decisões, cada uma com a minha recomendação. Nada disto foi aplicado no app: esta tarefa não escreveu código de produto.</p></header>
{"".join(q(i + 1, x["title"], x["body"], x["rec"]) for i, x in enumerate(QS))}
'''

SUMMARY = f'''<!-- status: {STATUS} -->
<div class="grid g3">
  <div class="card"><h3>O diagnóstico</h3><p>Hoje o Hive é o Zed com outro conteúdo: {C["zed_sentence"]}, a letra é a do Zed, e barras, abas e menus têm a mesma construção.</p><p>O resto é componente de prateleira: 91 pontos na 33.1.</p><p>Só os estados dos agentes são do Hive, e estão desenhados com ícones genéricos. É neles que a identidade pode morar.</p><p><a href="#diagnostico">Ver o diagnóstico ↓</a></p></div>
  <div class="card"><h3>O que mudou nesta rodada</h3>
    <p class="small">Você respondeu a várias perguntas hoje, e uma revisão independente achou nove problemas na versão anterior. O que mudou:</p>
    <ul>
      {"".join(f"<li>{x}</li>" for x in C["round2"])}
    </ul></div>
  <div class="card"><h3>A recomendação</h3>{C["summary_rec"]}<p><a href="#comparar">Ver por quê ↓</a> · <a href="#r">Ver peça por peça ↓</a> · <a href="#perguntas">As {len(QS)} perguntas ↓</a></p></div>
</div>
<div class="grid g4" style="margin-top:16px">
  <a class="card flat" href="#a" style="text-decoration:none;color:inherit"><b>A · Favo</b><br><span class="small">O Hive de hoje com cor, letra e estados que são dele. Custo: {C["a"]["cost"]}.</span></a>
  <a class="card flat" href="#b" style="text-decoration:none;color:inherit"><b>B · Sinal</b><br><span class="small">A interface não tem cor; a cor é dos agentes. Custo: {C["b"]["cost"]}.</span></a>
  <a class="card flat" href="#d" style="text-decoration:none;color:inherit"><b>D · Moderna</b><br><span class="small">Só contenção: nada chama atenção, a não ser um agente que precisa de você. Custo: {D["cost"]}.</span></a>
  <a class="card flat" href="#r" style="text-decoration:none;color:inherit"><b>Recomendada</b><br><span class="small">A Moderna como base, os estados que você aprovou, as abas do Favo e componentes desenhados para o Hive. Custo: {R["cost"]}.</span></a>
</div>
<p class="small" style="margin-top:14px">Como ler as imagens: as telas das direções são capturas do app de verdade (no transporte de teste, com uma folha de estilo de protótipo por cima). O que é desenho, e não captura, está marcado. Clique em qualquer imagem para ampliar; arraste a barra das comparações “hoje / proposta”.</p>

<div class="toolbar"><span class="lab">A recomendada, numa tela</span><div class="seg" data-target="#sum-hero" data-attr="mode" role="group" aria-label="Tema"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></div></div>
<div id="sum-hero" data-mode="dark" class="sum-hero">
  <figure class="shot"><img src="img/r/main-dark.webp" data-src-dark="img/r/main-dark.webp" data-src-light="img/r/main-light.webp" alt="A janela principal da recomendada" width="1440" height="900" loading="lazy"><figcaption><b>A janela principal da recomendada.</b> A Moderna como base, os estados que você aprovou, a aba aberta em destaque e o painel da direita com o cabeçalho que você aprovou. Três agentes na árvore, duas abas. <a href="#r">Ver a seção 6 ↓</a></figcaption></figure>
  <figure class="shot tree"><img src="img/r/approved-states-dark.webp" data-src-dark="img/r/approved-states-dark.webp" data-src-light="img/r/approved-states-light.webp" alt="A árvore aprovada, com os nove estados" width="264" height="840" loading="lazy"><figcaption><b>Os nove estados</b><br><span class="approved" style="margin-left:0">Aprovado pelo humano<br>em 2026-12-20</span></figcaption></figure>
</div>
'''
def out(name, text):
    # a value still waiting for a fork's report shows as "em preparação" while the section is being redone
    left = text.count("@@")
    if left and STATUS == "ok": raise SystemExit(f"{name}: {left} value(s) still marked @@")
    (SRC / "parts" / name).write_text(text.replace("@@", '<i class="small">(em preparação) </i>'))
out("80-compare.html", COMPARE)
out("90-questions.html", QUESTIONS)
out("00-summary.html", SUMMARY)
out("r/90-end.html", REC_END)
print("ok", STATUS, len(QS), "questions", len(MOVES), "moves")
