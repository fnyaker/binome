use super::*;
use serde_json::{Value, json};

fn tout_borne(source: &[u8], max: u64) -> Result<Vec<Lue>, String> {
    let mut lues = Vec::new();
    lire_borne(source, max, &mut |l| {
        lues.push(l);
        Ok(())
    })?;
    Ok(lues)
}

fn tout(v: &Value) -> Vec<Lue> {
    tout_borne(v.to_string().as_bytes(), MAX_CONVERSATION).unwrap()
}

fn une(v: Value) -> Conversation {
    match tout(&json!([v])).remove(0) {
        Lue::Conversation(c) => c,
        autre => panic!("{autre:?}"),
    }
}

/// Qui parle, et ce qu'il dit.
fn dits(c: &Conversation) -> Vec<(bool, &str)> {
    c.messages
        .iter()
        .map(|m| (m.humain, m.texte.as_str()))
        .collect()
}

fn noeud(parent: Option<&str>, role: &str, texte: &str, quand: f64) -> Value {
    json!({ "parent": parent, "children": [], "message": {
        "author": { "role": role }, "create_time": quand, "recipient": "all",
        "content": { "content_type": "text", "parts": [texte] }, "metadata": {},
    } })
}

fn chatgpt(mapping: Value, courant: Option<&str>) -> Value {
    json!({ "title": "Un titre", "create_time": 1700000000.5, "update_time": 1700000100.0,
        "conversation_id": "c1", "id": "autre", "current_node": courant, "mapping": mapping })
}

/// Un seul message de ChatGPT, tel quel.
fn seul(message: Value) -> Option<Message> {
    let c = chatgpt(json!({ "a": { "parent": null, "message": message } }), None);
    match tout(&json!([c])).remove(0) {
        Lue::Conversation(mut c) => Some(c.messages.remove(0)),
        Lue::Vide => None,
        Lue::Illisible => panic!("illisible"),
    }
}

#[test]
fn chatgpt_gives_the_branch_on_screen() {
    let arbre = json!({
        "racine": { "parent": null, "message": null },
        "sys": noeud(Some("racine"), "system", "consigne cachée", 1.0),
        "q": noeud(Some("sys"), "user", " Bonjour ", 1700000000.0),
        "vieille": noeud(Some("q"), "assistant", "réponse refaite", 1700000090.0),
        "r": noeud(Some("q"), "assistant", "Salut", 1700000010.0),
        "outil": noeud(Some("r"), "tool", "sortie d'outil", 1700000011.0),
        "fin": noeud(Some("outil"), "assistant", "Voilà", 1700000012.0),
    });
    let c = une(chatgpt(arbre.clone(), Some("fin")));
    assert_eq!(
        dits(&c),
        [(true, "Bonjour"), (false, "Salut"), (false, "Voilà")]
    );
    assert_eq!((c.service, c.origine.as_str()), (Service::ChatGpt, "c1"));
    assert_eq!(c.titre, "Un titre");
    assert_eq!(c.cree, "2023-11-14T22:13:20Z");
    assert_eq!(c.modifie, "2023-11-14T22:15:00Z");
    assert_eq!(c.messages[0].quand.as_deref(), Some("2023-11-14T22:13:20Z"));
    // Sans endroit connu : la branche du message le plus récent.
    for courant in [None, Some("disparu")] {
        let c = une(chatgpt(arbre.clone(), courant));
        assert_eq!(dits(&c), [(true, "Bonjour"), (false, "réponse refaite")]);
    }
}

#[test]
fn a_looping_tree_ends() {
    let arbre = json!({
        "a": noeud(Some("b"), "user", "un", 1.0),
        "b": noeud(Some("a"), "assistant", "deux", 2.0),
    });
    let c = une(chatgpt(arbre, Some("b")));
    assert_eq!(dits(&c), [(true, "un"), (false, "deux")]);
}

#[test]
fn chatgpt_keeps_what_was_shown() {
    let m = |role: &str, content: Value, plus: Value| {
        let mut m = json!({ "author": { "role": role }, "create_time": null, "content": content });
        m.as_object_mut()
            .unwrap()
            .extend(plus.as_object().unwrap().clone());
        seul(m)
    };
    let texte = |t: &str| json!({ "content_type": "text", "parts": [t] });
    assert_eq!(m("user", texte("vu"), json!({})).unwrap().texte, "vu");
    let cache = json!({ "metadata": { "is_visually_hidden_from_conversation": true } });
    assert_eq!(m("user", texte("caché"), cache), None);
    assert_eq!(
        m("assistant", texte("x"), json!({ "recipient": "python" })),
        None
    );
    for genre in ["thoughts", "user_editable_context", "code"] {
        let c = json!({ "content_type": genre, "parts": ["x"], "text": "x" });
        assert_eq!(m("assistant", c, json!({})), None, "{genre}");
    }
    // Une image, une question dictée, du texte.
    let parts = json!([
        { "content_type": "image_asset_pointer", "asset_pointer": "x", "text": "pas dit" },
        { "content_type": "audio_transcription", "text": "à la voix" },
        "  ", "puis au clavier"
    ]);
    let mixte = json!({ "content_type": "multimodal_text", "parts": parts });
    let lu = m("user", mixte.clone(), json!({})).unwrap();
    assert_eq!(lu.texte, "à la voix\n\npuis au clavier");
    assert_eq!(lu.pieces, [piece("", None)]);
    // Nommée, elle ne compte qu'une fois.
    let nommee = json!({ "metadata": { "attachments": [{ "name": "plan.png" }, {}] } });
    assert_eq!(
        m("user", mixte, nommee).unwrap().pieces,
        [piece("plan.png", None)]
    );
    let cent = json!({ "metadata": { "attachments": vec![json!({ "name": "a" }); 101] } });
    assert_eq!(m("user", texte("x"), cent).unwrap().pieces.len(), 100);
}

#[test]
fn a_chatgpt_canvas_is_a_document() {
    let canevas = |recipient: &str, content: Value| {
        seul(
            json!({ "author": { "role": "assistant" }, "recipient": recipient, "content": content }),
        )
    };
    let doc = json!({ "name": "lettre", "type": "document", "content": "Madame," }).to_string();
    let attendu = Some(vec![piece("lettre", Some("Madame,"))]);
    for contenu in [
        json!({ "content_type": "code", "text": doc }),
        json!({ "content_type": "text", "parts": [doc] }),
    ] {
        let lu = canevas("canmore.create_textdoc", contenu.clone());
        assert_eq!(lu.map(|m| m.pieces), attendu);
        assert_eq!(canevas("canmore.update_textdoc", contenu), None);
    }
    let abime = json!({ "content_type": "code", "text": "{" });
    assert_eq!(canevas("canmore.create_textdoc", abime), None);
}

#[test]
fn chatgpt_marks_are_not_read_as_text() {
    let texte = |t: &str| {
        let c = json!({ "content_type": "text", "parts": [t] });
        seul(json!({ "author": { "role": "assistant" }, "content": c })).map(|m| m.texte)
    };
    let brut = "Voir \u{e200}entity\u{e202}[\"city\",\"Paris\",\"France\"]\u{e201} et Lyon\u{e200}cite\u{e202}turn0search1\u{e201}.";
    assert_eq!(texte(brut).unwrap(), "Voir Paris et Lyon.");
    assert_eq!(texte("a \u{e200}cite").unwrap(), "a cite");
    assert_eq!(texte("\u{e200}cite\u{e202}x\u{e201}"), None);
}

fn parole(uuid: &str, parent: &str, sender: &str, texte: &str, quand: &str) -> Value {
    json!({ "uuid": uuid, "parent_message_uuid": parent, "sender": sender, "text": texte,
        "content": [{ "type": "text", "text": texte }], "created_at": quand,
        "attachments": [], "files": [] })
}

fn claude(messages: Value) -> Value {
    json!({ "uuid": "u1", "name": "Une\nidée", "created_at": "2025-03-01T10:00:00.123456Z",
        "updated_at": "2025-03-01T12:00:00+01:00", "account": { "uuid": "x" }, "chat_messages": messages })
}

#[test]
fn claude_gives_its_last_branch() {
    let racine = "00000000-0000-4000-8000-000000000000";
    let c = une(claude(json!([
        parole("a", racine, "human", "Bonjour", "2025-03-01T10:00:00Z"),
        parole("b", "a", "assistant", "ancienne", "2025-03-01T10:00:01Z"),
        parole("d", "c", "assistant", "Suite", "2025-03-01T10:03:00Z"),
        parole("c", "a", "human", "Refait", "2025-03-01T10:02:00Z"),
    ])));
    assert_eq!(dits(&c).len(), 3);
    assert!(!dits(&c).contains(&(false, "ancienne")));
    assert_eq!((c.service, c.origine.as_str()), (Service::Claude, "u1"));
    assert_eq!(c.titre, "Une idée");
    assert_eq!(c.cree, "2025-03-01T10:00:00Z");
    assert_eq!(c.modifie, "2025-03-01T11:00:00Z");
    // Sans liens, tous les messages, dans l'ordre.
    let c = une(claude(json!([
        { "sender": "human", "text": "un" },
        { "sender": "assistant", "text": "deux" },
        { "sender": "autre", "text": "trois" },
    ])));
    assert_eq!(dits(&c), [(true, "un"), (false, "deux")]);
    // Des liens qui bouclent s'arrêtent.
    let c = une(claude(json!([
        parole("a", "b", "human", "un", "2025-03-01T10:00:00Z"),
        parole("b", "a", "assistant", "deux", "2025-03-01T10:00:01Z"),
    ])));
    assert_eq!(dits(&c), [(true, "un"), (false, "deux")]);
}

#[test]
fn claude_keeps_the_dialogue_and_what_it_wrote() {
    let c = une(claude(json!([
        { "sender": "human", "text": "Regarde", "content": [],
          "attachments": [{ "file_name": "colle.txt", "extracted_content": " long texte " }],
          "files": [{ "file_name": "colle.txt" }, { "file_name": "photo.jpg" }] },
        { "sender": "assistant", "text": "tout mêlé", "content": [
            { "type": "thinking", "thinking": "pensée" },
            { "type": "text", "text": "Je cherche." },
            { "type": "tool_use", "name": "web_search", "input": { "query": "q" } },
            { "type": "tool_result", "content": "résultat" },
            { "type": "tool_use", "name": "artifacts", "input": { "title": "Plan", "content": "# Un" } },
            { "type": "tool_use", "name": "artifacts", "input": { "title": "Plan", "command": "update" } },
            { "type": "tool_use", "name": "create_file", "input": { "path": "/a.py", "file_text": "x = 1" } },
            { "type": "text", "text": "Voilà.", "citations": [] },
        ] },
    ])));
    assert_eq!(
        dits(&c),
        [(true, "Regarde"), (false, "Je cherche.\n\nVoilà.")]
    );
    let colle = piece("colle.txt", Some("long texte"));
    assert_eq!(c.messages[0].pieces, [colle, piece("photo.jpg", None)]);
    let ecrits = [piece("Plan", Some("# Un")), piece("/a.py", Some("x = 1"))];
    assert_eq!(c.messages[1].pieces, ecrits);
    let cent = vec![json!({ "file_name": "a", "extracted_content": "t" }); 101];
    let c = une(claude(json!([{ "sender": "human", "attachments": cent }])));
    assert_eq!(c.messages[0].pieces.len(), 100);
}

#[test]
fn dates_come_from_the_messages_when_the_conversation_has_none() {
    let mut v = claude(json!([
        parole("a", "", "human", "un", "2025-01-02T00:00:00Z"),
        parole("b", "a", "assistant", "deux", "2025-01-03T00:00:00Z"),
    ]));
    v["created_at"] = Value::Null;
    v["updated_at"] = json!("n'importe quoi");
    let c = une(v.clone());
    assert_eq!(c.cree, "2025-01-02T00:00:00Z");
    assert_eq!(c.modifie, "2025-01-03T00:00:00Z");
    v["created_at"] = json!("2024-01-01T00:00:00Z");
    v["chat_messages"] = json!([{ "sender": "human", "text": "un" }]);
    let c = une(v);
    assert_eq!(c.modifie, "2024-01-01T00:00:00Z");
    assert_eq!(date(&json!(1e300)), None);
    assert_eq!(date(&json!(true)), None);
}

#[test]
fn what_is_not_understood_is_counted_not_guessed() {
    let vide = claude(json!([{ "sender": "human", "text": " " }]));
    let mut sans_id = claude(json!([{ "sender": "human", "text": "x" }]));
    sans_id["uuid"] = json!("");
    let mal_ecrite = json!({ "uuid": "u", "chat_messages": "texte" });
    let bonne = claude(json!([{ "sender": "human", "text": "x" }]));
    let lues = tout(&json!([vide, sans_id, mal_ecrite, 3, { "id": "x" }, bonne]));
    assert_eq!(lues[0], Lue::Vide);
    assert!(lues[1..5].iter().all(|l| *l == Lue::Illisible), "{lues:?}");
    assert!(matches!(lues[5], Lue::Conversation(_)));
    assert_eq!(lues.len(), 6);
}

#[test]
fn a_file_is_a_list_or_one_conversation() {
    let c = claude(json!([{ "sender": "human", "text": "x" }])).to_string();
    let lire = |t: &str| tout_borne(t.as_bytes(), MAX_CONVERSATION);
    assert_eq!(lire(&c).unwrap().len(), 1);
    assert_eq!(lire(&format!("\u{feff} \n[{c}]\n")).unwrap().len(), 1);
    // Des blancs plus longs que le tampon.
    let loin = format!("{}[{c},{c}]", " ".repeat(200_000));
    assert_eq!(lire(&loin).unwrap().len(), 2);
    assert_eq!(lire("[]").unwrap(), []);
    for mauvais in ["", "  ", "PK", "\"x\"", "[", "[] x", "{", &format!("[{c}")] {
        let e = lire(mauvais).unwrap_err();
        assert!(e.contains("abîmé"), "{mauvais} : {e}");
    }
}

#[test]
fn each_conversation_is_bounded_not_the_whole() {
    let c = claude(json!([{ "sender": "human", "text": "x" }])).to_string();
    let max = c.len() as u64 + 2;
    let beaucoup = format!("[{}]", vec![c.clone(); 20].join(","));
    assert_eq!(tout_borne(beaucoup.as_bytes(), max).unwrap().len(), 20);
    let mut lues = 0;
    let grosse = format!("[{c},{{\"a\":\"{}\"}}]", "x".repeat(c.len()));
    let e = lire_borne(grosse.as_bytes(), max, &mut |_| {
        lues += 1;
        Ok(())
    });
    assert!(e.unwrap_err().contains("démesurée"));
    assert_eq!(lues, 1);
    assert_eq!(MAX_CONVERSATION, 268_435_456);
}

#[test]
fn whoever_receives_can_stop_everything() {
    let c = claude(json!([{ "sender": "human", "text": "x" }]));
    let mut lues = 0;
    let e = lire(json!([c, c, c]).to_string().as_bytes(), &mut |_| {
        lues += 1;
        if lues == 2 {
            Err("plein".into())
        } else {
            Ok(())
        }
    });
    assert_eq!((e, lues), (Err("plein".into()), 2));
}

#[test]
fn half_an_emoji_does_not_lose_the_conversation() {
    let brut = r#"[{"uuid":"u","name":"Fin \ud83d","chat_messages":[{"sender":"human","text":"\udc00 a\\ud83d \ud83d\ude00 \ud83dé\n"}]}]"#;
    let lues = tout_borne(brut.as_bytes(), MAX_CONVERSATION).unwrap();
    let Lue::Conversation(c) = &lues[0] else {
        panic!("{lues:?}")
    };
    assert_eq!(c.titre, "Fin \u{fffd}");
    assert_eq!(dits(c), [(true, "\u{fffd} a\\ud83d 😀 \u{fffd}é")]);
    assert_eq!(sans_moities("a\\"), "a\\");
    assert_eq!(
        sans_moities("\\ud83d\\ud83d\\ude00"),
        "\\ufffd\\ud83d\\ude00"
    );
}

#[test]
fn long_things_are_cut() {
    let long = "é".repeat(MAX_TEXTE + 1);
    let mut v = claude(json!([{ "sender": "human", "text": long }]));
    v["name"] = json!("t".repeat(MAX_NOM + 1));
    let c = une(v);
    assert_eq!(c.titre.len(), MAX_NOM);
    let t = &c.messages[0].texte;
    assert!(t.ends_with("é […]"));
    assert_eq!(t.chars().count(), MAX_TEXTE + 4);
    assert_eq!(texte(&"é".repeat(MAX_TEXTE)).chars().count(), MAX_TEXTE);
    // Entre deux mots : la moitié d'un secret du coffre ne se reconnaîtrait plus.
    assert_eq!(nom(&format!("un {}", "t".repeat(MAX_NOM))), "un");
    assert_eq!(
        nom(&format!("a {} x", "t".repeat(MAX_NOM - 2))).len(),
        MAX_NOM
    );
    assert_eq!(texte(&format!("un\n{}", "é".repeat(MAX_TEXTE))), "un […]");
    // Trop de messages : les derniers restent.
    let beaucoup: Vec<Value> = (0..=MAX_MESSAGES)
        .map(|i| json!({ "sender": "human", "text": i.to_string() }))
        .collect();
    let c = une(claude(json!(beaucoup)));
    assert_eq!(c.messages.len(), MAX_MESSAGES);
    assert_eq!(c.messages[0].texte, "1");
}

#[test]
fn a_service_has_a_code_and_a_name() {
    for s in Service::TOUS {
        assert_eq!(Service::lire(s.code()), Some(s));
        assert_eq!(json!(s), json!(s.code()));
    }
    assert_eq!(Service::lire("gemini"), None);
    assert_eq!(Service::TOUS.map(Service::nom), ["ChatGPT", "Claude"]);
}

#[test]
fn a_blank_attachment_keeps_only_its_name() {
    let mut m = parole("a", "", "human", "Bonjour", "2025-01-01T00:00:00Z");
    m["attachments"] = json!([
        { "file_name": "vide.txt", "extracted_content": "  \n" },
        { "file_name": "plein.txt", "extracted_content": "du texte" },
    ]);
    let c = une(claude(json!([m])));
    let pieces: Vec<_> = c.messages[0]
        .pieces
        .iter()
        .map(|p| (p.nom.as_str(), p.texte.as_deref()))
        .collect();
    assert_eq!(
        pieces,
        [("vide.txt", None), ("plein.txt", Some("du texte"))]
    );
}
