//! Interface do `ditar`: um `NSStatusItem` na barra de menu e nada mais.
//!
//! O app **é** o daemon: o event tap, o microfone e o Whisper rodam neste
//! mesmo processo. Isso é o que faz o TCC conceder as permissões ao Ditar —
//! não ao Terminal, e não a um binário solto em `target/release/examples`.
//!
//! Não existe janela principal nem Dock: `LSUIElement` no bundle e
//! `Accessory` aqui. O menu mostra o estado ao vivo, permite trocar o atalho e
//! leva ao painel certo quando falta permissão.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSControlStateValueOff,
    NSControlStateValueOn, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPasteboard, NSStatusBar,
    NSStatusItem,
};
use objc2_foundation::{
    MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSTimer, NSString,
};

use crate::captura::{self, Alvo as CapturaAlvo};
use crate::config::{Config, Mode, PasteMode};
use crate::estado::Estado;

// ------------------------------------------------------------------- delegate

struct Ivars {
    estado: Arc<Estado>,
    item: RefCell<Option<Retained<NSStatusItem>>>,
    /// Delegado do menu (precisa viver enquanto o menu existir).
    delegado_menu: RefCell<Option<Retained<DelegadoMenu>>>,
    /// Timer de 0,5 s: ícone, retry do atalho e pedidos de permissão.
    timer: RefCell<Option<Retained<NSTimer>>>,
    /// Instante do último pedido de permissão (folga de 3 s entre diálogos).
    ultimo_pedido: RefCell<Option<std::time::Instant>>,
    /// O usuário já viu a explicação inicial?
    explicou: RefCell<bool>,
}

unsafe impl Send for Ivars {}
unsafe impl Sync for Ivars {}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct App;

    unsafe impl NSObjectProtocol for App {}

    unsafe impl NSApplicationDelegate for App {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            self.instalar_icone();
            self.instalar_menu();
            self.timer_de_atualizacao();
            crate::iniciar(self.ivars().estado.clone());
            // As boas-vindas entram depois que o runloop está rodando: modal
            // antes do `app.run()` não desenha direito.
            if !crate::permissoes::estado().completo() {
                let alvo: &AnyObject = self;
                unsafe {
                    NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                        0.6,
                        alvo,
                        sel!(boasVindas:),
                        None,
                        false,
                    )
                };
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _n: &NSNotification) {
            crate::parar();
        }
    }

    impl App {
        #[unsafe(method(tick:))]
        fn tick(&self, _t: Option<&AnyObject>) {
            self.atualizar_icone();
            // Tecla escolhida no menu: o tap guardou o keycode, aqui ele vira
            // config. Fica no timer porque o callback do tap não pode fazer
            // I/O (bloquear ali faz o macOS desativar o tap).
            if let Some((alvo, keycode)) = captura::pegar() {
                if let Some(delegado) = self.ivars().delegado_menu.borrow().clone() {
                    delegado.aplicar_captura(alvo, keycode);
                }
                crate::eventos::ocioso();
            } else if captura::ativo().is_none() {
                // Pedido expirou (ou foi cancelado com Esc): sai do estado
                // "aperte a tecla" sem deixar o ícone mentindo.
                if matches!(self.ivars().estado.status(), crate::estado::Status::Escolhendo(_)) {
                    crate::eventos::ocioso();
                }
            }
            // O usuário libera permissões em Ajustes enquanto o app roda:
            // aqui é onde o atalho ganha a segunda chance, sem reabrir nada.
            crate::tentar_de_novo(&self.ivars().estado);
            self.guiar_permissoes();
        }

        /// Primeira abertura: explica o que vai ser pedido, **antes** de o
        /// macOS empilhar três diálogos sem contexto.
        #[unsafe(method(boasVindas:))]
        fn boas_vindas(&self, _t: Option<&AnyObject>) {
            if *self.ivars().explicou.borrow() {
                return;
            }
            *self.ivars().explicou.borrow_mut() = true;
            if crate::permissoes::estado().completo() {
                return;
            }
            use objc2_app_kit::{NSAlert, NSAlertStyle};
            let alerta = NSAlert::new(self.mtm());
            alerta.setMessageText(&NSString::from_str("Bem-vindo ao Ditar"));
            alerta.setInformativeText(&NSString::from_str(
                "O Ditar precisa de três permissões, e o macOS vai pedir uma de cada vez:\n\n\
                 • Microfone — gravar a sua fala (o áudio não sai do Mac)\n\
                 • Acessibilidade — colar o texto no app em foco\n\
                 • Monitoramento de Entrada — perceber a tecla do atalho\n\n\
                 O ícone do microfone fica na barra de menu; clique nele para ver\
                 o que ainda falta.",
            ));
            alerta.setAlertStyle(NSAlertStyle::Informational);
            alerta.addButtonWithTitle(&NSString::from_str("Começar"));
            alerta.addButtonWithTitle(&NSString::from_str("Depois"));
            alerta.runModal();
            // Zera a folga: o primeiro pedido pode sair no próximo tique.
            self.ivars().ultimo_pedido.borrow_mut().take();
        }

        /// Um pedido por vez, com folga entre eles.
        #[unsafe(method(guiar:))]
        fn guiar(&self, _t: Option<&AnyObject>) {
            self.guiar_permissoes();
        }
    }
);

impl App {
    fn novo(mtm: MainThreadMarker, estado: Arc<Estado>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            estado,
            item: RefCell::new(None),
            delegado_menu: RefCell::new(None),
            timer: RefCell::new(None),
            ultimo_pedido: RefCell::new(None),
            explicou: RefCell::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn instalar_icone(&self) {
        let barra = NSStatusBar::systemStatusBar();
        let item = barra.statusItemWithLength(-1.0);
        *self.ivars().item.borrow_mut() = Some(item);
        self.atualizar_icone();
    }

    fn instalar_menu(&self) {
        let Some(item) = self.ivars().item.borrow().clone() else {
            return;
        };
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        let delegado = DelegadoMenu::novo(mtm, self.ivars().estado.clone());
        menu.setDelegate(Some(ProtocolObject::from_ref(&*delegado)));
        item.setMenu(Some(&menu));
        *self.ivars().delegado_menu.borrow_mut() = Some(delegado);
    }

    fn guiar_permissoes(&self) {
        if !*self.ivars().explicou.borrow() {
            return;
        }
        let pendente = crate::permissoes::proximo_pedido();
        if pendente == crate::permissoes::Pendente::Nada {
            return;
        }
        // Folga entre pedidos: o diálogo anterior precisa sumir da tela antes
        // do próximo, senão o macOS empilha as janelas de novo.
        let agora = std::time::Instant::now();
        if let Some(ultimo) = *self.ivars().ultimo_pedido.borrow() {
            if agora.duration_since(ultimo) < std::time::Duration::from_secs(3) {
                return;
            }
        }
        *self.ivars().ultimo_pedido.borrow_mut() = Some(agora);
        crate::permissoes::pedir_pendente(pendente);
    }

    /// Timer de 0,5 s: o estado muda em threads (gravação, transcrição) e o
    /// ícone tem que acompanhar sem a UI ser notificada por callback.
    fn timer_de_atualizacao(&self) {
        let alvo: &AnyObject = self;
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.5,
                alvo,
                sel!(tick:),
                None,
                true,
            )
        };
        *self.ivars().timer.borrow_mut() = Some(timer);
    }

    fn atualizar_icone(&self) {
        let Some(item) = self.ivars().item.borrow().clone() else {
            return;
        };
        let (simbolo, dica) = self.ivars().estado.status().simbolo();
        if let Some(botao) = item.button(self.mtm()) {
            botao.setImage(Some(&icone(simbolo, &dica)));
            let texto = format!("ditar — {dica}");
            botao.setToolTip(Some(&NSString::from_str(&texto)));
        }
    }
}

fn icone(nome: &str, dica: &str) -> Retained<NSImage> {
    let img = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(nome),
        Some(&NSString::from_str(dica)),
    )
    .unwrap_or_else(NSImage::new);
    img.setTemplate(true);
    img
}

// --------------------------------------------------------- delegate do menu

struct IvarsMenu {
    estado: Arc<Estado>,
    /// Evita que o `menuNeedsUpdate` dispare o próprio atalho ao reconstruir.
    reconstruindo: AtomicBool,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = IvarsMenu]
    struct DelegadoMenu;

    unsafe impl NSObjectProtocol for DelegadoMenu {}

    unsafe impl NSMenuDelegate for DelegadoMenu {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            self.montar(menu);
        }
    }

    impl DelegadoMenu {
        // Ações: todas mudam a config, salvam e reiniciam o daemon.
        #[unsafe(method(escolherTecla:))]
        fn escolher_tecla(&self, remetente: Option<&AnyObject>) {
            let Some(item) = remetente.and_then(|o| o.downcast_ref::<NSMenuItem>()) else {
                return;
            };
            let Some(valor) = item.representedObject() else {
                return;
            };
            let nome = valor
                .downcast_ref::<NSString>()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut cfg = self.ivars().estado.config();
            cfg.key = nome.clone();
            // Modificador em hold (é o que a mão espera); tecla comum em
            // toggle, porque apertar e soltar uma letra a cada frase cansa.
            cfg.mode = if crate::teclas::modificador(&nome) {
                Mode::Hold
            } else {
                Mode::Toggle
            };
            self.aplicar(cfg);
        }

        /// "Escolher tecla…": a próxima tecla apertada vira o atalho. Quem
        /// escuta é o event tap do daemon; o resultado sai no `tick`.
        #[unsafe(method(capturarTecla:))]
        fn capturar_tecla(&self, remetente: Option<&AnyObject>) {
            let alvo = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
                .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
                .unwrap_or_else(|| "principal".to_string());
            let (alvo, rotulo) = match alvo.as_str() {
                "segunda" => (CapturaAlvo::Segunda, "a segunda tecla"),
                _ => (CapturaAlvo::Principal, "a tecla do ditado"),
            };
            if !crate::atalho_ativo() {
                self.avisar(
                    "O atalho não está ativo",
                    "Sem o Monitoramento de Entrada liberado não há como ler a tecla.\n\n\
                     Libere em Ajustes > Privacidade e Segurança > Monitoramento de Entrada \
                     e clique em Ditar > Reiniciar o ditado.",
                );
                return;
            }
            crate::captura::pedir(alvo);
            crate::eventos::captura(Some(rotulo));
        }

        #[unsafe(method(escolherModo:))]
        fn escolher_modo(&self, remetente: Option<&AnyObject>) {
            let Some(valor) = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
            else {
                return;
            };
            let modo = valor
                .downcast_ref::<NSString>()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut cfg = self.ivars().estado.config();
            cfg.mode = if modo == "toggle" { Mode::Toggle } else { Mode::Hold };
            self.aplicar(cfg);
        }

        #[unsafe(method(escolherSegunda:))]
        fn escolher_segunda(&self, remetente: Option<&AnyObject>) {
            let Some(valor) = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
            else {
                return;
            };
            let nome = valor
                .downcast_ref::<NSString>()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut cfg = self.ivars().estado.config();
            if nome == "desligada" {
                cfg.key2.clear();
            } else {
                cfg.key2 = nome.clone();
                cfg.mode2 = if crate::teclas::modificador(&nome) {
                    Mode::Hold
                } else {
                    Mode::Toggle
                };
            }
            self.aplicar(cfg);
        }

        #[unsafe(method(escolherMicrofone:))]
        fn escolher_microfone(&self, remetente: Option<&AnyObject>) {
            let Some(valor) = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
            else {
                return;
            };
            let id = valor
                .downcast_ref::<NSString>()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut cfg = self.ivars().estado.config();
            // "" = o padrao do sistema, que segue quando o usuario pluga um
            // headset. Escolher um id fixo congela aquele microfone.
            cfg.microphone = id.trim().to_string();
            self.aplicar(cfg);
        }

        #[unsafe(method(escolherEntrega:))]
        fn escolher_entrega(&self, remetente: Option<&AnyObject>) {
            let Some(valor) = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
            else {
                return;
            };
            let modo = valor
                .downcast_ref::<NSString>()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut cfg = self.ivars().estado.config();
            cfg.paste = match modo.as_str() {
                "type" => PasteMode::Type,
                "none" => PasteMode::None,
                _ => PasteMode::Clipboard,
            };
            self.aplicar(cfg);
        }

        #[unsafe(method(alternarSom:))]
        fn alternar_som(&self, _s: Option<&AnyObject>) {
            let mut cfg = self.ivars().estado.config();
            cfg.sound = !cfg.sound;
            self.aplicar(cfg);
        }

        #[unsafe(method(alternarLogin:))]
        fn alternar_login(&self, _s: Option<&AnyObject>) {
            let quer = !crate::instalar::inicio_no_login_ativo();
            if let Err(e) = crate::instalar::definir_inicio_no_login(quer) {
                self.avisar("Não consegui mudar o início no login", &e);
            }
        }

        #[unsafe(method(pedirPermissoes:))]
        fn pedir_permissoes(&self, _s: Option<&AnyObject>) {
            crate::permissoes::pedir(crate::permissoes::Qual::Tudo);
        }

        #[unsafe(method(abrirPainel:))]
        fn abrir_painel(&self, remetente: Option<&AnyObject>) {
            let painel = remetente
                .and_then(|o| o.downcast_ref::<NSMenuItem>())
                .and_then(|i| i.representedObject())
                .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
                .unwrap_or_else(|| crate::permissoes::PAINEL_ACESSIBILIDADE.to_string());
            crate::permissoes::abrir_ajustes(&painel);
        }

        #[unsafe(method(copiarUltimo:))]
        fn copiar_ultimo(&self, _s: Option<&AnyObject>) {
            let texto = self.ivars().estado.ultimo_texto();
            if texto.is_empty() {
                return;
            }
            let prancheta = NSPasteboard::generalPasteboard();
            prancheta.clearContents();
            prancheta.setString_forType(&NSString::from_str(&texto), unsafe {
                objc2_app_kit::NSPasteboardTypeString
            });
        }

        #[unsafe(method(abrirConfig:))]
        fn abrir_config(&self, _s: Option<&AnyObject>) {
            let caminho = crate::config::config_path();
            let _ = crate::config::write_example();
            let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(
                &caminho.to_string_lossy(),
            ));
            let _ = objc2_app_kit::NSWorkspace::new().openURL(&url);
        }

        #[unsafe(method(reiniciar:))]
        fn reiniciar(&self, _s: Option<&AnyObject>) {
            crate::reiniciar();
        }

        #[unsafe(method(sair:))]
        fn sair(&self, _s: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

impl DelegadoMenu {
    /// Tecla capturada pelo tap: grava `key`/`key2` e avisa quando a
    /// escolha vai brigar com a digitação.
    fn aplicar_captura(&self, alvo: CapturaAlvo, keycode: u16) {
        let nome = crate::teclas::nome_de(keycode);
        let rotulo = crate::teclas::rotulo(&nome);
        let mut cfg = self.ivars().estado.config();
        let comum = !crate::teclas::modificador(&nome);
        match alvo {
            CapturaAlvo::Principal => {
                // A tecla antiga virava um atalho fantasma ao ser capturada
                // como a segunda: mantém a config coerente.
                if cfg.key2 == nome {
                    cfg.key2.clear();
                }
                cfg.key = nome.clone();
                cfg.mode = if comum { Mode::Toggle } else { Mode::Hold };
            }
            CapturaAlvo::Segunda => {
                if cfg.key == nome {
                    // Mesma tecla nas duas pontas não tem o que fazer: a
                    // captura na segunda desliga a segunda em vez de criar
                    // um atalho duplicado.
                    cfg.key2.clear();
                    self.aplicar(cfg);
                    self.avisar(
                        "Essa já é a tecla do ditado",
                        &format!(
                            "{rotulo} já é a tecla principal; a segunda tecla ficou desligada."
                        ),
                    );
                    return;
                }
                cfg.key2 = nome.clone();
                cfg.mode2 = if comum { Mode::Toggle } else { Mode::Hold };
            }
        }
        self.aplicar(cfg);
        if comum && crate::teclas::digitavel(&nome) {
            self.avisar(
                &format!("Atalho salvo: {rotulo}"),
                &format!(
                    "Cuidado: {rotulo} escreve um caractere quando apertada, então o ditado \
                     vai disparar junto com a digitação. Teclas que não escrevem nada \
                     (Page Up, Page Down, F13…) são melhores como atalho."
                ),
            );
        }
    }

    fn novo(mtm: MainThreadMarker, estado: Arc<Estado>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(IvarsMenu {
            estado,
            reconstruindo: AtomicBool::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn aplicar(&self, cfg: Config) {
        if let Err(e) = crate::config::salvar(&cfg) {
            self.avisar("Não consegui salvar o config", &e.to_string());
            return;
        }
        // Aplica no tap que já está aberto. Antes isto reiniciava o app (o
        // tap não sabia trocar de tecla sem ser recriado) — cada clique no
        // menu custava um relaunch e ~1 s recarregando o modelo.
        crate::trocar(&cfg);
    }

    fn avisar(&self, titulo: &str, corpo: &str) {
        use objc2_app_kit::{NSAlert, NSAlertStyle};
        let alerta = NSAlert::new(self.mtm());
        alerta.setMessageText(&NSString::from_str(titulo));
        alerta.setInformativeText(&NSString::from_str(corpo));
        alerta.setAlertStyle(NSAlertStyle::Informational);
        alerta.addButtonWithTitle(&NSString::from_str("OK"));
        alerta.runModal();
    }

    fn montar(&self, menu: &NSMenu) {
        if self.ivars().reconstruindo.swap(true, Ordering::SeqCst) {
            return;
        }
        let mtm = self.mtm();
        let estado = &self.ivars().estado;
        let cfg = estado.config();
        let status = estado.status();
        let permissoes = crate::permissoes::estado();

        menu.removeAllItems();

        // 1) Estado
        let titulo = item(&mtm, "ditar", None);
        titulo.setEnabled(false);
        menu.addItem(&titulo);
        let linha_estado = item(&mtm, &status.texto(), None);
        linha_estado.setEnabled(false);
        menu.addItem(&linha_estado);
        if !estado.atalho().is_empty() {
            let atalho = item(&mtm, &estado.atalho(), None);
            atalho.setEnabled(false);
            menu.addItem(&atalho);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));

        // 2) Atalho
        let submenu_tecla = NSMenu::new(mtm);
        let atual = if cfg.key.trim().is_empty() {
            "option_right"
        } else {
            cfg.key.as_str()
        };
        // A tecla atual que não está na lista curta (capturada do teclado) é
        // mostrada no topo, marcada: senão o submenu pareceria não ter escolha
        // nenhuma feita.
        let conhecida = crate::teclas::no_menu().any(|t| t.nome == atual);
        if !conhecida {
            let entrada = item_com_valor(&mtm, &crate::teclas::rotulo(atual), atual);
            entrada.setState(NSControlStateValueOn);
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherTecla:))); };
            submenu_tecla.addItem(&entrada);
            submenu_tecla.addItem(&NSMenuItem::separatorItem(mtm));
        }
        for tecla in crate::teclas::no_menu() {
            let entrada = item_com_valor(&mtm, tecla.rotulo, tecla.nome);
            entrada.setState(if tecla.nome == atual {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherTecla:))); };
            submenu_tecla.addItem(&entrada);
        }
        submenu_tecla.addItem(&NSMenuItem::separatorItem(mtm));
        let capturar = item_com_valor(&mtm, "Escolher tecla…", "principal");
        unsafe { capturar.setTarget(Some(self)); };
        unsafe { capturar.setAction(Some(sel!(capturarTecla:))); };
        submenu_tecla.addItem(&capturar);
        let item_tecla = item(&mtm, &format!("Tecla do ditado: {}", crate::teclas::rotulo(atual)), None);
        item_tecla.setSubmenu(Some(&submenu_tecla));
        menu.addItem(&item_tecla);

        let submenu_modo = NSMenu::new(mtm);
        for (rotulo, valor) in [
            ("Segurar para falar", "hold"),
            ("Apertar para começar/parar", "toggle"),
        ] {
            let entrada = item_com_valor(&mtm, rotulo, valor);
            entrada.setState(if (cfg.mode == Mode::Toggle) == (valor == "toggle") {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherModo:))); };
            submenu_modo.addItem(&entrada);
        }
        let item_modo = item(&mtm, "Modo da tecla", None);
        item_modo.setSubmenu(Some(&submenu_modo));
        menu.addItem(&item_modo);

        let submenu_segunda = NSMenu::new(mtm);
        let atual2 = if cfg.key2.trim().is_empty() {
            "desligada"
        } else {
            cfg.key2.as_str()
        };
        let desligada = item_com_valor(&mtm, "Desligada", "desligada");
        desligada.setState(if atual2 == "desligada" {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        unsafe { desligada.setTarget(Some(self)); };
        unsafe { desligada.setAction(Some(sel!(escolherSegunda:))); };
        submenu_segunda.addItem(&desligada);
        submenu_segunda.addItem(&NSMenuItem::separatorItem(mtm));
        if !crate::teclas::no_menu().any(|t| t.nome == atual2) {
            let entrada = item_com_valor(&mtm, &crate::teclas::rotulo(atual2), atual2);
            entrada.setState(NSControlStateValueOn);
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherSegunda:))); };
            submenu_segunda.addItem(&entrada);
            submenu_segunda.addItem(&NSMenuItem::separatorItem(mtm));
        }
        for tecla in crate::teclas::no_menu() {
            let entrada = item_com_valor(&mtm, tecla.rotulo, tecla.nome);
            entrada.setState(if tecla.nome == atual2 {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherSegunda:))); };
            submenu_segunda.addItem(&entrada);
        }
        submenu_segunda.addItem(&NSMenuItem::separatorItem(mtm));
        let capturar2 = item_com_valor(&mtm, "Escolher tecla…", "segunda");
        unsafe { capturar2.setTarget(Some(self)); };
        unsafe { capturar2.setAction(Some(sel!(capturarTecla:))); };
        submenu_segunda.addItem(&capturar2);
        let item_segunda = item(
            &mtm,
            &format!("Segunda tecla: {}", crate::teclas::rotulo(atual2)),
            None,
        );
        item_segunda.setSubmenu(Some(&submenu_segunda));
        menu.addItem(&item_segunda);

        // 3) Microfone. A lista e relida aqui: plugar um headset tem que
        // aparecer sem reiniciar o app, e o item mostra qual esta em uso.
        let microfones = crate::audio::microfones();
        let escolhido = cfg.microphone.trim().to_string();
        let submenu_mic = NSMenu::new(mtm);
        let padrao_nome = microfones
            .iter()
            .find(|m| m.padrao)
            .map(|m| m.nome.clone())
            .unwrap_or_else(|| "padrão do sistema".into());
        let rotulo_padrao = format!("Padrão do sistema ({padrao_nome})");
        let automatico = item_com_valor(&mtm, &rotulo_padrao, "");
        automatico.setState(if escolhido.is_empty() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        unsafe { automatico.setTarget(Some(self)); };
        unsafe { automatico.setAction(Some(sel!(escolherMicrofone:))); };
        submenu_mic.addItem(&automatico);
        if !microfones.is_empty() {
            submenu_mic.addItem(&NSMenuItem::separatorItem(mtm));
        }
        for mic in &microfones {
            let entrada = item_com_valor(&mtm, &mic.nome, &mic.id);
            entrada.setState(if !escolhido.is_empty() && escolhido == mic.id {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherMicrofone:))); };
            submenu_mic.addItem(&entrada);
        }
        // O id guardado sumiu (headset desconectado): fica visivel no menu em
        // vez de o ditado cair calado no padrao.
        if !escolhido.is_empty() && !microfones.iter().any(|m| m.id == escolhido) {
            let sumido = item_com_valor(
                &mtm,
                "(microfone escolhido não encontrado — usando o padrão)",
                &escolhido,
            );
            sumido.setEnabled(false);
            submenu_mic.addItem(&sumido);
        }
        let item_mic = item(&mtm, "Microfone", None);
        item_mic.setSubmenu(Some(&submenu_mic));
        menu.addItem(&item_mic);

        // 4) Entrega
        let submenu_entrega = NSMenu::new(mtm);
        for (rotulo, valor) in [
            ("Colar (clipboard)", "clipboard"),
            ("Digitar", "type"),
            ("Só copiar", "none"),
        ] {
            let entrada = item_com_valor(&mtm, rotulo, valor);
            let atual = match cfg.paste {
                PasteMode::Clipboard => "clipboard",
                PasteMode::Type => "type",
                PasteMode::None => "none",
            };
            entrada.setState(if valor == atual {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            unsafe { entrada.setTarget(Some(self)); };
            unsafe { entrada.setAction(Some(sel!(escolherEntrega:))); };
            submenu_entrega.addItem(&entrada);
        }
        let item_entrega = item(&mtm, "Entrega do texto", None);
        item_entrega.setSubmenu(Some(&submenu_entrega));
        menu.addItem(&item_entrega);

        let som = item(
            &mtm,
            if cfg.sound {
                "Bipes: ligados"
            } else {
                "Bipes: desligados"
            },
            Some(sel!(alternarSom:)),
        );
        unsafe { som.setTarget(Some(self)) };
        menu.addItem(&som);

        menu.addItem(&NSMenuItem::separatorItem(mtm));

        // 5) Permissões (o que falta, e o painel certo)
        for (nome, ok, painel) in permissoes.linhas() {
            let entrada = item(&mtm, &crate::permissoes::linha(nome, ok), None);
            match painel {
                Some(painel) => {
                    unsafe { entrada.setTarget(Some(self)); };
                    unsafe { entrada.setAction(Some(sel!(abrirPainel:))); };
                    let valor = NSString::from_str(painel);
                    unsafe { entrada.setRepresentedObject(Some(&*valor)) };
                }
                None => entrada.setEnabled(false),
            }
            menu.addItem(&entrada);
        }
        if !permissoes.completo() {
            let pedir = item(&mtm, "Pedir permissões…", Some(sel!(pedirPermissoes:)));
            unsafe { pedir.setTarget(Some(self)) };
            menu.addItem(&pedir);
        }

        // 6) Sistema
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let login = item(
            &mtm,
            if crate::instalar::inicio_no_login_ativo() {
                "Abrir no login: ligado"
            } else {
                "Abrir no login: desligado"
            },
            Some(sel!(alternarLogin:)),
        );
        unsafe { login.setTarget(Some(self)) };
        menu.addItem(&login);

        let ultimo = estado.ultimo_texto();
        if !ultimo.is_empty() {
            let resumo = if ultimo.chars().count() > 44 {
                format!("{}…", ultimo.chars().take(44).collect::<String>())
            } else {
                ultimo
            };
            let copiar = item(&mtm, &format!("Copiar último: {resumo}"), Some(sel!(copiarUltimo:)));
            unsafe { copiar.setTarget(Some(self)) };
            menu.addItem(&copiar);
        }

        let config = item(&mtm, "Editar config.toml…", Some(sel!(abrirConfig:)));
        unsafe { config.setTarget(Some(self)) };
        menu.addItem(&config);

        let reiniciar = item(&mtm, "Reiniciar o ditado", Some(sel!(reiniciar:)));
        unsafe { reiniciar.setTarget(Some(self)) };
        menu.addItem(&reiniciar);

        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let sair = item(&mtm, "Sair do Ditar", Some(sel!(sair:)));
        unsafe { sair.setTarget(Some(self)) };
        menu.addItem(&sair);

        self.ivars().reconstruindo.store(false, Ordering::SeqCst);
    }
}

fn item(mtm: &MainThreadMarker, titulo: &str, acao: Option<objc2::runtime::Sel>) -> Retained<NSMenuItem> {
    let menu_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(*mtm),
            &NSString::from_str(titulo),
            acao,
            &NSString::from_str(""),
        )
    };
    menu_item
}

fn item_com_valor(
    mtm: &MainThreadMarker,
    titulo: &str,
    valor: &str,
) -> Retained<NSMenuItem> {
    let entrada = item(mtm, titulo, None);
    let objeto = NSString::from_str(valor);
    // O AppKit retém o `representedObject`: soltar o NSString aqui é seguro.
    unsafe { entrada.setRepresentedObject(Some(&*objeto)) };
    entrada
}

// ------------------------------------------------------------------- entrada

/// Monta o app e roda o runloop do AppKit. Bloqueia até o usuário sair.
pub fn rodar(estado: Arc<Estado>) -> ! {
    let mtm = MainThreadMarker::new().expect("o app tem que rodar na thread principal");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = App::novo(mtm, estado);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
    std::process::exit(0);
}
