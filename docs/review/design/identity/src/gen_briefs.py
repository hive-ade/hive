#!/usr/bin/env python3
"""Section 4 (the three briefs side by side). Palettes are read from the directions' theme files."""
import json, sys
from pathlib import Path
SRC = Path(__file__).resolve().parent
sys.path.insert(0, str(SRC / "logo"))
import final as F
IMG = SRC.parent / "identity" / "img"
sys.path.insert(0, str(SRC))
from end_data import C as _C
COST = {k: _C[k]["cost"] for k in ("a", "b", "d")}

def theme(k):
    try: return json.loads((SRC / "dir" / k / "theme.json").read_text())
    except Exception: return {}
def pal(k, mode):
    v = theme(k).get(mode, {}).get("vars", {})
    keys = ["--bg", "--panel", "--bar", "--text", "--accent", "--state-working", "--state-subagents", "--state-permission", "--state-you", "--state-error", "--state-idle", "--state-ended"]
    return '<div class="pal">' + "".join(f'<i style="background:{v.get(x, "#888")}" title="{x} {v.get(x, "")}"></i>' for x in keys) + "</div>"

D = {
 "a": dict(name="Favo", font="Atkinson Hyperlegible Next", fontnote="Atkinson Hyperlegible Next na interface. O terminal e o código continuam na Hive Mono.",
   idea="O Hive de hoje, com cor, letra e estados que são dele. A janela não muda de lugar.",
   princ="Âmbar é você · Os estados são a assinatura",
   themes="Hive Dark e Hive Light, em tonalidade neutra (a primeira versão era verde; a comparação está no começo da seção A)",
   color="O âmbar aparece num lugar só: num agente que espera você. O botão principal é neutro, como todo o resto.",
   states="Uma família só: a <b>célula</b>, o hexágono da marca. Parede tracejada girando (trabalhando), três pontos (subagentes), célula cheia de âmbar com um sinal vazado (permissão, plano, pergunta), anel com ponto (aguardando você), × (erro), ✓ (ocioso), célula tampada (encerrado).",
   shape="Cantos de 4 a 8 px, ícones Phosphor mantidos para o resto.",
   layout="Nenhuma mudança de lugar. Só aparência.",
   moves="#23 e #32 (tema, paleta e a pele das peças do protótipo), #55 (letra da interface), #54 só nos estados, 18.5 (ícone da barra de menus), 18.44 (logo), e a cor de “modificado” no git, que sai do amarelo e vira azul. As cores dos estados continuam sete. A lista completa está na <a href='#mudancas'>seção 5</a>.",
   cost=COST["a"], risk="Baixo. O risco é parecer “o mesmo app pintado”.", hero="dark"),
 "b": dict(name="Sinal", font="Instrument Sans", fontnote="Instrument Sans na interface, um pouco estreita. O terminal, o código e os nomes de worktree continuam na Hive Mono.",
   idea="A interface não tem cor nenhuma. A cor é dos agentes.",
   princ="A atenção é o produto · Os estados são a assinatura",
   themes="Hive Dark (grafite) e Hive Light (branco de papel)",
   color="Sem cor de destaque: botão principal em preto ou branco, foco em tinta. Tudo o que tem cor na tela é um agente, um diff ou o terminal.",
   states="Sete silhuetas diferentes: anel com arco girando (trabalhando), anel com três pontos (subagentes), losango cheio com chave, linhas ou ? (permissão, plano, pergunta), disco cheio (aguardando você), quadrado com × (erro), círculo vazado (ocioso), traço (encerrado).",
   shape="Cantos de 2 px ou retos, fios de 1 px. Ícones Phosphor mantidos; só os estados são desenhos nossos.",
   layout="Duas peças novas, e só duas: uma <b>fileira com o estado de cada agente</b> na barra de título e uma <b>linha de 2 px na cor do estado</b> em cima de cada aba de agente.",
   moves="#23 e #32 (tema, paleta, duas peças novas e a pele das outras), #55 (letra da interface), #54 só nos estados, 18.5 (ícone da barra de menus), 18.44 (logo), e a cor de “modificado” no git, que vira azul. As cores dos estados continuam sete. A lista completa está na <a href='#mudancas'>seção 5</a>.",
   cost=COST["b"], risk="Médio. O risco é ficar frio demais, ou perto do Linear e do Codex.", hero="dark"),
 "d": dict(name="Moderna", font="Inter", fontnote="Inter na interface. Propõe também a Geist Mono no terminal e no código; manter a Hive Mono não custa nada.",
   idea="Nada chama atenção, a não ser um agente que precisa de você.",
   princ="A atenção é o produto · Observar, não mandar",
   themes="Hive Dark e Hive Light, neutros. O escuro fica na luminosidade do tema de hoje, de propósito",
   color="Neutra. O âmbar só aparece quando um agente precisa de você. Botão principal em claro sobre escuro (ou o inverso).",
   states="Discos e anéis sem desenho dentro, tirados do logo (a Opção A, o Anel), em <b>três cores só</b>: neutro (trabalhando, subagentes, ocioso, encerrado), âmbar (é a sua vez), vermelho (erro). O tipo de pedido vem escrito ao lado.",
   shape="Cantos de 6, 8 e 10 px, concêntricos; fios finos; sombra só no que flutua.",
   layout="A mesma janela de hoje, com uma mudança de construção: a área de trabalho vira um painel recuado na janela, com linha fina e cantos de 10 px.",
   moves="#23 e #32 (tema, paleta, painel recuado, abas em pílula, aviso sem faixa), o mapeamento de estados (três cores em vez de sete; permissão, plano e pergunta viram o mesmo disco), #55 (as duas letras), #54 só nos estados, 18.5 (ícone da barra de menus), 18.44 (logo), e a cor de “modificado” no git, que vira azul. A lista completa está na <a href='#mudancas'>seção 5</a>.",
   cost=COST["d"], risk="Baixo a médio. O risco é ficar anônima, parecida com o Linear ou o Cursor.", hero="dark"),
}
ORDER = ["a", "b", "d"]
def card(k):
    d = D[k]; img = f"img/{k}/main-{d['hero']}.webp"
    has = (IMG / k / f"main-{d['hero']}.webp").exists()
    shot = f'<figure class="shot" style="margin:0;border-radius:0;border-width:1px 0"><img src="{img}" alt="Direção {k.upper()}, janela principal" width="1440" height="900" loading="lazy"></figure>' if has else '<p class="pending" style="margin:0 20px 12px">imagens em preparação…</p>'
    return f'''<article>
  <div class="hd"><span class="l">{k.upper()}</span>
    <h3 style="font-family:'{d["font"]}',var(--sans)">{d["name"]}</h3><p>{d["idea"]}</p></div>
  {pal(k, "dark")}{pal(k, "light")}
  {shot}
  <div class="bd"><dl>
    <dt>Princípios em que se apoia</dt><dd>{d["princ"]}</dd>
    <dt>Temas</dt><dd>{d["themes"]}</dd>
    <dt>Cor</dt><dd>{d["color"]}</dd>
    <dt>Letra</dt><dd><span style="font:500 26px/1.2 '{d["font"]}',var(--sans)">Hive 0123 Aa Gg Rr</span><br>{d["fontnote"]}</dd>
    <dt>Estados dos agentes</dt><dd>{d["states"]}</dd>
    <dt>Forma</dt><dd>{d["shape"]}</dd>
    <dt>O que muda de lugar</dt><dd>{d["layout"]}</dd>
    <dt>Decisões que mexe</dt><dd>{d["moves"]}</dd>
    <dt>Custo e risco</dt><dd><b>{d["cost"]}</b>. {d["risk"]}</dd>
  </dl></div>
  <a class="go" href="#{k}">Ver a direção {k.upper()} inteira ↓</a>
</article>'''

def trees():
    cols = [("today", "Hoje", "Ícones de prateleira tingidos."), ("a", "A · Favo", "Células: vazia, tracejada, cheia, tampada."), ("b", "B · Sinal", "Cada estado, uma silhueta e uma cor."), ("d", "D · Moderna", "Uma família redonda, em três cores só.")]
    cols = [c for c in cols if (IMG / c[0] / "states-dark.webp").exists() and (IMG / c[0] / "states-light.webp").exists()]
    figs = "".join(f'<figure class="shot" style="margin:0"><img src="img/{k}/states-dark.webp" data-src-dark="img/{k}/states-dark.webp" data-src-light="img/{k}/states-light.webp" alt="A árvore de agentes: {t}" width="264" height="842" loading="lazy"><figcaption><b style="color:var(--ink)">{t}</b><br>{d}</figcaption></figure>' for k, t, d in cols)
    return f'''<h3 style="margin-top:40px">A assinatura: a mesma árvore, lado a lado</h3>
<p>A mesma cena, com os nove estados de agente de verdade: com subagentes, aguardando permissão, aguardando você, aguardando o plano, erro, encerrado, trabalhando, parado e aguardando resposta. É aqui que as três direções mais se separam, e é aqui que o Hive deixa de parecer outro app.</p>
<div class="toolbar"><div class="seg" data-target="#trees4" data-attr="mode" role="group" aria-label="Tema"><button type="button" data-value="dark" aria-pressed="true">Escuro</button><button type="button" data-value="light" aria-pressed="false">Claro</button></div></div>
<div class="grid g{len(cols)}" id="trees4" data-mode="dark" style="align-items:start">{figs}</div>'''

HTML = f'''<!-- status: ok -->
<header><span class="num">4 · As três direções</span><h2>Três identidades: a pele nova, o instrumento e a moderna</h2>
<p class="sub">As três obedecem aos mesmos princípios e nenhuma toca nos atalhos (#35) nem no que o Hive faz. A <b>A</b> muda a pele e mantém a janela. A <b>B</b> tira toda a cor da interface e acrescenta duas peças. A <b>D</b> é a mais contida: o desenho de um bom produto de hoje, com poucos detalhes que são só do Hive. Cada faixa de cores mostra, da esquerda para a direita: três superfícies, o texto, a cor de ação e as sete cores de estado (tema escuro em cima, claro embaixo).</p></header>
<div class="note"><p><b>O que mudou depois do seu retorno.</b> A direção C saiu (nota no fim desta seção) e entrou a D. Aprendi com a C que originalidade empilhada vira ruído: um conceito aplicado a cada elemento chama mais atenção do que o trabalho dos agentes, e é isso que dá cara de “feito por IA”. A D faz o contrário: nenhuma peça nova, e a identidade em quatro detalhes exatos (os estados, a marca, um âmbar que quase nunca aparece, a letra). A mesma régua passou pela A e pela B, que perderam enfeites e nomes inventados.</p><p><b>O que mudou depois da revisão independente.</b> A régua tinha só uma metade. Contenção sozinha também parece “feita por IA”: grafite, linhas finas, Inter e botão branco são a cara padrão dos apps gerados hoje, e a D caía aí. A D continua nesta seção como a opção “só contenção”, com esse risco escrito. A recomendação deixou de ser uma mistura de D com A e virou uma direção desenhada peça por peça, na <a href='#r'>seção 6</a>. Cada direção ganhou a tabela do teste com as duas metades e a lista completa das decisões que ela muda.</p></div>
<div class="brief3">{"".join(card(k) for k in ORDER)}</div>
{trees()}
<details class="discarded"><summary>Direção C — descartada pelo humano em 2026-12-20: originalidade acima da usabilidade</summary>
<p>A C (“Apiário”) redesenhava a janela: uma fila fixa no topo da barra lateral, projetos como caixas com uma cor cada, abas em pílula, etiquetas com o nome do estado. Suas palavras: “a originalidade se sobressaiu e ficou horrível, e ficou com um design 100% feito por IA”. Ela não é mais comparada nem recomendada, e as telas dela saíram da página.</p></details>
<p class="small" style="margin-top:14px">Todas as letras citadas têm licença SIL Open Font 1.1, que permite embutir no app: Atkinson Hyperlegible Next (Braille Institute), Instrument Sans (Instrument), Inter (Rasmus Andersson). Nenhuma é IBM Plex.</p>
'''
(SRC / "parts" / "40-briefs.html").write_text(HTML); print("ok")
