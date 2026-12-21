"""The director's texts after the human's answers of 2026-12-20 (21:18 to 21:45): the combination is theirs, the state
family of the recommended tree is approved, the tabs got the fix they asked for.  Applied over end_data.C by
end_data.py's last line."""

COST, LESS = "cerca de 43 pontos (36 a 46)", "31"


def apply(C, ANEL):
    R, Q = C["r"], C["questions"]
    R.update({
     "cost": COST, "cost_sum": "43",
     "cost_rows": [
      ("33.3", "O par de temas como arquivos de tema, padrão só em instalação nova (3). A letra embutida, com a licença (1). O componente de estado aprovado, em todos os lugares desta passada (3). O painel recuado, a árvore e os degraus de superfície, que são o que sobra dos 8 pontos da D (3). O logo: ícone da barra de menus (2) e a saída da barra de título, mais a tela Sobre (1). A barra de status com a conexão perdida (1,5).", "14,5"),
      ("33.4", "As abas no estilo do Favo com o conserto do destaque, a fila sob carga, a tela dividida, o foco da divisão. A D tinha 3 aqui.", "4"),
      ("33.5", "Editor, diff e revisões: igual à D. Não foi redesenhado nesta rodada.", "3"),
      ("33.6", "Vistas do painel direito: igual à D. Não foi redesenhado nesta rodada.", "3"),
      ("33.7", "Diálogo, botões, seleção, Ajustes como vista e a dica (8; 6 sem a dica). Menus, lista do sino e avisos (4, dos quais 1,5 já estavam na conta da D). A lista de temas nos Ajustes (0,5). A D tinha 3 aqui.", "11"),
      ("33.8", "As três telas sem conteúdo: nenhum projeto, worktree sem terminal, conexão perdida. A D tinha 0.", "2"),
      ("33.9", "O que a D já tinha: conferência de contraste, movimento reduzido, imagens de referência dos testes (2). Mais: estados (1), letra (1), referência de chaves de tema (1), palavras dos componentes novos (0,5).", "5,5"),
     ],
     "cost_note": "Um ponto é mais ou menos uma tarefa pequena da Etapa 33. A conta soma o que cada peça custa segundo quem a desenhou nesta rodada, tirando o que se repetia. O ícone do app fica fora, como nas outras direções: é uma tarefa própria (2 pontos, pelo procedimento da 18.44). A faixa vai de 36 (sem a dica, com os Ajustes mais simples) a 46 (se o painel recuado der trabalho em tela cheia e nas divisões). A D pura custa 22; a diferença são os componentes, que na D só trocam de pele, e três peças que aqui têm conta própria: temas como arquivos, estados e logo.",
     "identity": [4, "Pelos estados que você aprovou, que se leem sem depender da cor, e por componentes com estrutura própria: o pé com a linha de fato, o menu que diz no que você clicou, o aviso de erro que separa o que falhou do motivo. Continua contida: a identidade está em como as peças se comportam, não num grafismo."],
     "states": [5, "Aprovados por você em 20/12. Os cinco grupos se leem a 11 px até num cinza só: muda a massa e a silhueta, não só a cor. Permissão, plano e pergunta mantêm um recorte cada. Limite: a 11 px os três recortes só se separam olhando de perto."],
     "risk": "Médio. Custa mais que as outras e mexe em mais padrões do protótipo (#32), alguns deles decisões suas (ícones nos menus, o aviso, os Ajustes como diálogo). Os estados você já aprovou; os componentes você ainda não viu no app de verdade.",
     "piece_frame": "A da D, com as abas no estilo do Favo: a ativa é a orelha do painel, e se destaca da barra",
     "piece_states": "<b>Aprovada por você (20/12):</b> células em três cores; quanto mais tinta, mais o agente depende de você",
     "piece_color": "A da D: nenhuma cor de destaque; âmbar e vermelho só nos agentes",
    })
    R["open"] = [
     "<b>Você ainda não viu no app:</b> os componentes novos (diálogo, Ajustes, menus, avisos, telas vazias) e o logo corrigido. As capturas são do app de verdade com uma folha de protótipo por cima, numa tela comum (1x) e paradas.",
     "<b>Movimento e movimento reduzido:</b> estão escritos nas folhas e não foram capturados.",
     "<b>Abas:</b> não capturei aba fixada, aba de pré-visualização, aba com selo, aba com arquivo não salvo, aba com progresso, nem o arrastar. O degrau entre a aba ativa e a barra (1,16:1 no escuro, 1,12:1 no claro) é igual ou maior que o de hoje, mas não chega a 3:1: quem marca a aba é a superfície, a tinta do título e o X, como hoje.",
     "<b>Diálogos:</b> só “New worktree” e a confirmação de apagar; o app tem mais 11 arquivos de diálogo. O pé do diálogo ainda repete um nome recusado como se fosse fato.",
     "<b>Ajustes:</b> 3 das 13 seções.",
     "<b>Menus e avisos:</b> não capturei menu com submenu, o menu de arquivo nem a lista do sino com menções. Do aviso refeito faltam: o movimento no app de verdade, “Restarting…” sem ação, e ele sob outros temas. A separação entre “o que falhou” e “o motivo” precisa que o aviso carregue o detalhe à parte (mudança só no front-end); o protótipo corta no primeiro “: ”.",
     "<b>Conexão perdida:</b> desenhada para o serviço local, onde os terminais acabam com o serviço. Num serviço remoto eles ficam guardados por alguns minutos (26.15); essa variante está descrita, não desenhada.",
     "<b>Sob outros temas:</b> só a janela principal e a árvore de estados.",
     "<b>Editor, diff e painel direito</b> (33.5 e 33.6) levam a base da D e não foram redesenhados nesta rodada.",
     "<b>Leitura com pessoas</b> e tritanopia: não testadas. Deuteranopia e protanopia foram simuladas.",
    ]
    # what today's Hive already solves, checked one by one against the combination (the human's rule, 2026-12-20)
    R["today"] = [
     ("A aba ativa se destaca da barra de abas", "Hoje a barra tem uma superfície e a aba ativa outra. Na recomendada eu tinha perdido isso, e você apontou.", "Consertado: barra na cor da moldura, aba ativa na cor do painel. Degrau de 1,16:1 (escuro) e 1,12:1 (claro); hoje é 1,12:1 e 1,10:1."),
     ("O cabeçalho do painel da direita", "Hoje é uma barra com o nome da vista à esquerda e o X na ponta; a vista se troca no trilho de ícones. Na recomendada eu tinha posto uma aba ali, e você apontou que não faz sentido.", "Consertado, e <b>aprovado por você em 20/12/2026</b>: um título na superfície do painel, o X de hoje, a worktree logo abaixo. A mesma aba fora do lugar saiu de Configurações. Regra nova: uma forma quer dizer a mesma coisa em todo lugar."),
     ("A linha selecionada da árvore", "Hoje a linha do agente da aba ativa tem um fundo mais claro.", "Mantido: a linha selecionada tem a superfície própria, e os estados têm pelo menos 3:1 sobre ela."),
     ("O X da aba ativa", "Hoje ele aparece na aba ativa e ao passar o ponteiro.", "Mantido."),
     ("O tempo do agente na árvore", "Hoje, em 264 px, o tempo some atrás de reticências.", "Melhor que hoje: o tempo tem coluna própria e nunca é cortado."),
     ("O anel de foco", "Hoje todo controle com foco tem um anel visível.", "Mantido, em tinta, com pelo menos 3:1 em todas as superfícies (conferido pela ferramenta de contraste)."),
     ("Contraste de texto e de ícones", "Os temas de hoje têm 72 pares abaixo dos pisos da 33.19.", "Melhor que hoje: 0 pares abaixo do piso."),
     ("Com muitas abas, achar a aba ativa", "Hoje a fila rola de lado.", "Mudou: a ativa mantém o nome e as outras encolhem. É uma mudança de comportamento, não um conserto pedido; fica para você decidir (pergunta 9)."),
     ("Ícones nos menus", "Hoje cada item tem um ícone, por um pedido seu (7.7).", "Mudou: saem. É uma decisão sua que a proposta desfaz; a versão com ícones está capturada (pergunta 9)."),
     ("O aviso (toast)", "Hoje é um cartão no canto, acima da barra de status, com faixa de cor (10.3). Na recomendada eu tinha trocado por um bloco colado na barra de status, e você recusou.", "Refeito: fica no lugar de hoje, com a largura, o limite de três, os tempos e o X de hoje. Sai só a faixa de cor; o erro ganha título e motivo. Está em <a href='#r-avisos'>“Avisos, dica e lista do sino”</a>."),
     ("Aba fixada, pré-visualização, selo, arquivo não salvo, progresso", "Hoje cada um tem a sua marca na aba.", "<b>Não conferido:</b> não capturei esses casos. Antes de implementar a 33.4, eles precisam ser conferidos um por um."),
    ]
    R["ai_rows"] = [
     ("Um conceito em cada elemento", "Não. São três detalhes que se repetem, cada um com uma função; fora eles, nada se repete."),
     ("Um desenho em miniatura para cada coisa", "Não. As células não têm desenho dentro: têm massa, e um recorte simples nos três pedidos. Menus, avisos e títulos não têm ícone."),
     ("Brilho, degradê, movimento de enfeite", "Não. Só se move a célula de quem trabalha e o que você aciona."),
     ("Grafite neutro e linhas finas como ideia única", "O grafite fica, de propósito: é a luminosidade a que você está acostumado. Mas as divisões grandes são degraus de superfície (moldura, painel, aba), e a linha fina fica só dentro de listas."),
     ("Inter ou Geist por padrão", "Não. Atkinson Hyperlegible Next, escolhida por medida; o terminal continua em Hive Mono."),
     ("Botão principal branco invertido", "Não. Contorno, peso e a tecla ao lado."),
     ("Abas em pílula", "Não. A aba do Favo: a ativa é um pedaço do painel, na cor dele; a barra é a moldura."),
     ("Diálogo em cartão no centro, com rótulos empilhados", "Não. Um painel pequeno, com o formulário em tabela e, no pé, a linha de fato com o que vai existir no disco."),
     ("Tela vazia de ícone, título, texto e botão", "Não. Sem marca. O título, a ação com a tecla e a legenda dos nove estados."),
     ("Aviso em cartão no canto, com ícone e X", "O aviso é o mesmo objeto de um menu, no canto que você definiu na 10.3: sem faixa de cor, sem ícone, sem sombra pesada, sem cor de estado. O X fica. A primeira tentativa (um bloco colado na barra de status) você recusou, e saiu."),
     ("Um ícone em cada linha de menu; etiquetas em pílula", "Não. O menu é só texto e começa dizendo no que você clicou. (É a peça que desfaz um pedido seu; veja a pergunta 9.)"),
    ]

    def move(name, **cells):
        for m in C["moves"]:
            if m["name"].startswith(name):
                m.update(cells)
                return
        raise KeyError(name)
    move("Abas", r=(1, "As abas no estilo do Favo: a ativa é um pedaço do painel, na cor dele; a barra e as inativas ficam na cor da moldura. Só a aba de agente tem algo na frente (o estado); aba de arquivo e de terminal perdem o ícone. Com muitas abas, a ativa mantém o nome e as outras encolhem (hoje a fila rola)."))
    move("Cor de destaque", r=(1, "Nenhuma. O botão principal tem contorno, peso e a tecla ao lado; o foco é um anel em tinta."))
    move("Diálogos, menus", r=(1, "Diálogo: um painel pequeno, com o formulário em tabela e a linha de fato no pé; sem X. Menu: começa com a faixa que diz no que você clicou. Tela vazia: sem marca, com a legenda dos estados (muda a tela 1e do protótipo). O erro de um campo é tinta, não vermelho. Uma peça nova: a dica."))
    move("A cor de cada estado", r=(1, "<b>Aprovado por você em 20/12/2026.</b> Três cores nos temas Hive Dark e Hive Light: neutro (trabalhando, com subagentes, parado, encerrado), âmbar (permissão, plano, pergunta e aguardando você), vermelho (erro). O laranja de “aguardando você” deixa de existir: ele se distingue dos pedidos pela forma, meia célula. Na barra de menus, o ícone fica neutro enquanto os agentes só trabalham (hoje fica azul). O arquivo de decisões é você quem atualiza."))
    move("“Os três amarelos", r=(0, "Fica como a decisão diz: um recorte em cada célula cheia (uma barra, duas linhas, um “?”). Aprovado junto com a árvore."))
    move("Aviso", r=(1, "Só a aparência: sai a faixa colorida, o erro ganha título e motivo, e a ação vira um botão de contorno. O canto, a folga da barra de status, a largura, o limite de três, os tempos e o X que você definiu ficam. A ideia de prender o aviso à barra de status, que você recusou, saiu."))
    move("A linha do agente", r=(1, "Só a forma, aprovada junto com a árvore: o tempo vai para a direita, numa coluna, e nunca é cortado; “ctx” sobe para a linha do título."))
    move("Ícones só do Phosphor", r=(1, "Os nove estados são desenhos nossos (decorre da aprovação da árvore). Todo o resto continua Phosphor. Nas abas, só a de agente tem ícone."))
    i = next(k for k, m in enumerate(C["moves"]) if m["name"].startswith("Diálogos, menus"))
    C["moves"].insert(i + 1, {"id": "#47", "name": "Ajustes num diálogo", "today": "Os ajustes abrem num diálogo sobre a janela; valem na hora e ficam num arquivo do serviço.",
      "a": (0, ""), "b": (0, ""), "d": (0, ""), "r": (1, "Deixam de ser um diálogo e viram uma vista da janela: seções na moldura, conteúdo no painel. O arquivo, as chaves, o atalho e o “vale na hora” não mudam.")})

    C["round2"] = [
     "<b>A recomendada agora é a combinação que você descreveu:</b> a Moderna como base, os estados que você aprovou na árvore e as abas no estilo do Favo. Está na <a href='#r'>seção 6</a>.",
     "<b>Os estados da árvore estão aprovados e congelados</b> (20/12, 21:34). O que a aprovação muda nas decisões está na lista da <a href='#mudancas'>seção 5</a>.",
     "<b>As abas:</b> a aba aberta voltou a se destacar da barra, como no Hive de hoje. O antes e o depois estão na <a href='#r-abas'>seção 6</a>.",
     "<b>O painel da direita</b> não tem mais aba: tem um título e o X, como hoje. Você aprovou o cabeçalho novo (20/12). Aba fica só onde há abas: <a href='#r-formas'>seção 6</a>.",
     "<b>O aviso (toast)</b> que você recusou foi refeito, junto com a dica e a lista do sino: <a href='#r-avisos'>seção 6</a>.",
     "<b>“Moderna, mas genérica”:</b> diálogos, menus, ajustes, avisos e telas vazias ganharam estrutura própria, com três detalhes que se repetem.",
     f"<b>O logo, {ANEL},</b> parecia um ícone de carregamento. Foi corrigido, com uma regra só: <a href='#logo'>seção 3</a>.",
     "<b>Toda captura de estados</b> mostra agora os nove de verdade, com erro e encerrado, em todas as direções.",
     "<b>O teste “parece feito por IA?”</b> ganhou a segunda metade, o modelo pronto. A D e a primeira mistura caíam nela: <a href='#teste-ia'>seção 2</a>.",
     "<b>As decisões que cada direção muda</b> estão numa lista só: <a href='#mudancas'>seção 5</a>.",
     "<b>A recomendada em One Dark, One Light e num tema seu:</b> o que é identidade fixa e o que o tema troca.",
     "<b>As direções A, B e D</b> ficam como referência, mais curtas: o detalhe de cada uma abre com um clique.",
    ]

    C["recommendation"] = f"""<h3 id="recomendacao">A recomendação: a combinação da seção 6</h3>
<p>Ela deixou de ser só minha. Ao longo do dia você disse o que queria, e a recomendação é isso, desenhado como uma coisa só:</p>
<ol>
  <li><b>A base é a Moderna (D):</b> painel recuado, grafite na luminosidade de hoje, nenhuma cor de destaque. Você gostou do desenho dela e disse que era “genérica”.</li>
  <li><b>Os estados são os que você aprovou na árvore</b> (20/12): as células em três cores. Estão congelados; eu só os levo iguais aos outros lugares.</li>
  <li><b>As abas seguem o estilo do Favo</b>, com o conserto que você pediu: a aba aberta se destaca da barra, como no Hive de hoje.</li>
  <li><b>A resposta ao “genérica”:</b> diálogos, menus, ajustes, avisos e telas vazias com estrutura própria, e três detalhes que se repetem. Cada um está capturado no app, com o que é do Hive e por que não é o padrão do modelo.</li>
  <li><b>A letra da interface é a Atkinson Hyperlegible Next</b>, que é a do Favo, agora confirmada por medida: é a única das seis que separa <code>I</code> de <code>l</code>, tem zero cortado, e ocupa menos largura que a IBM Plex e a Inter na linha de agente. A letra do terminal não muda.</li>
  <li><b>O logo é a Opção A (o Anel), corrigida</b>, com uma regra só, e fora da janela.</li>
</ol>
<p><b>O custo é a soma das peças:</b> {COST}. É quase o dobro da D pura (22), porque só aqui o desenho dos componentes entra na conta; nas outras eles só trocam de pele. A conta, passada por passada, está no fim da seção 6.</p>
<p><b>O que já está decidido e o que não está.</b> Decidido por você: a base, os estados, o estilo das abas. Ainda seu para decidir: os componentes, peça por peça (pergunta 9), a letra, o logo corrigido e o que fazer com quem já usa One Dark. Você ainda não viu os componentes no app de verdade: as capturas são do app com uma folha de protótipo por cima, a 1x e paradas.</p>
<p><b>Se você quiser menos:</b> a mesma base, os estados aprovados, as abas, a letra e o logo, sem os componentes novos, custa cerca de {LESS} pontos. Os componentes podem entrar depois, um a um.</p>"""
    C["summary_rec"] = f"<p>A <b>combinação da seção 6</b>, que é a que você descreveu: a Moderna (D) como base, <b>os estados que você aprovou na árvore</b>, as <b>abas no estilo do Favo</b> com a aba aberta em destaque, <b>componentes com estrutura própria</b> (a resposta ao “genérica”), a letra escolhida por medida e o logo que você escolheu, a <b>Opção A (o Anel)</b>, corrigido. Custo somado: {COST}.</p>"

    Q[0] = {"title": "A combinação da seção 6 é o que você quer?",
      "body": "<p>A Moderna (D) como base, os estados que você aprovou na árvore, as abas no estilo do Favo com a aba aberta em destaque, e os componentes com estrutura própria. A, B e D ficam na página como referência.</p>",
      "rec": "sim. É o que você descreveu hoje; o que falta decidir está nas perguntas seguintes, peça por peça."}
    Q[1] = {"title": "Estados dos agentes: aprovados. Só uma confirmação",
      "body": "<p><span class='approved' style='margin-left:0'>Aprovado pelo humano em 2026-12-20</span></p><p>Você aprovou os estados da árvore da recomendada: as células em três cores (neutro, âmbar, vermelho). Isso responde também à pergunta das cores: você tinha pedido para ver as duas regras lado a lado, e elas continuam na seção 6, fechadas, como registro.</p><p>O que a aprovação muda no <code>docs/hive.md</code>, e que é você quem escreve: na tabela “Mapeamento de estados”, trabalhando (azul), com subagentes (roxo) e parado (verde) passam a neutro nos temas do Hive; “aguardando você” (laranja) passa a dividir o âmbar com permissão, plano e pergunta, e se distingue pela forma. A #54 ganha a exceção dos desenhos de estado. A linha do agente (#52) mantém o conteúdo e muda a forma: o tempo numa coluna à direita.</p><p><b>A confirmação:</b> a aprovação foi da árvore. Eu levei a mesma família, igual, para as abas, a lista do sino, os menus e a barra de menus. Na barra de menus isso quer dizer que o ícone fica neutro enquanto os agentes só trabalham (hoje ele fica azul).</p>",
      "rec": "confirmar que vale para todos esses lugares, inclusive a barra de menus. Em One Dark, One Light ou num tema seu, as sete cores continuam."}
    Q[4]["body"] = Q[4]["body"] + "<p>Com os estados aprovados em três cores, o ícone fica neutro enquanto os agentes só trabalham, âmbar quando um precisa de você e vermelho no erro. O desenho dos cinco casos está na seção 6, em “A família aprovada, igual nos outros lugares”.</p>"
    Q[6] = {"title": "Desenhos próprios: só os estados e o logo?",
      "body": "<p>A decisão #54 diz: só Phosphor, e nenhum SVG desenhado à mão além do logo. Ao aprovar os estados da árvore você já abriu uma exceção: os nove estados são desenhos nossos. Todo o resto continua Phosphor, no peso de hoje.</p>",
      "rec": "sim, e só eles. É a exceção que mais dá identidade pelo menor custo."}
    Q[8] = {"title": "Os componentes novos: quais entram?",
      "body": "<p>É aqui que a proposta mais mexe no protótipo (#32) e em decisões suas. Cada peça é independente: dá para aprovar uma e recusar outra. A regra que passei a seguir depois do seu conserto das abas: o que o Hive de hoje já resolve não pode ficar pior.</p><ol><li><b>O painel recuado</b> dentro da moldura (é a base da Moderna, de que você gostou).</li><li><b>As abas no estilo do Favo</b>, com a aba aberta em destaque (você pediu).</li><li><b>Só a aba de agente tem ícone</b> na frente; aba de arquivo e de terminal ficam só com o nome.</li><li><b>Com muitas abas</b>, a ativa mantém o nome e as outras encolhem. Hoje a fila rola de lado.</li><li><b>O diálogo</b> como um painel pequeno, com o formulário em tabela e a linha de fato no pé; sem X.</li><li><b>Os Ajustes como uma vista da janela</b>, e não um diálogo (mexe na #47).</li><li><b>Menus sem ícones</b>, começando pela faixa que diz no que você clicou. Desfaz um pedido seu (7.7, de 2026-09-25); a versão com ícones está capturada na seção 6.</li><li><b>O aviso (toast) refeito</b>: no lugar e no tamanho de hoje, com a aparência de um menu; sai a faixa de cor, e o erro ganha título e motivo. Da 10.3 muda só a aparência. A primeira versão você recusou.</li><li><b>A tela vazia</b> sem marca, com a legenda dos nove estados (mexe na tela 1e do protótipo).</li><li><b>A dica</b> (tooltip) com a tecla: uma peça nova.</li><li><b>O erro de um campo em tinta</b>, e não em vermelho.</li></ol>",
      "rec": "aprovar agora 1, 2, 5 e 9, que não desfazem nada que você decidiu. Para 3, 4, 6, 7, 8, 10 e 11, olhar no app de verdade antes: são as que mudam um comportamento de hoje ou uma decisão sua. Se eu tivesse de escolher sem você: ficaria com 3, 6 e 10; manteria os ícones nos menus (7) e a fila que rola (4) como hoje, até você ver a alternativa funcionando."}
