//! `contact` : service minimaliste de formulaire de contact pour sites
//! statiques. Reçoit un POST, le valide strictement et le relaie par mail via
//! un serveur SMTP existant.
//!
//! Organisation :
//! - [`forms`] / [`settings`] : configuration (fichier partagé / environnement) ;
//! - [`validate`], [`token`], [`ratelimit`], [`origin`] : règles anti-abus ;
//! - [`service`] : le cas d'usage, indépendant du transport ;
//! - [`mail`] : composition et envoi (trait [`mail::MailSender`]) ;
//! - [`http`] : adaptation HTTP (axum) ;
//! - [`render`] : génération du HTML du formulaire.

pub mod clock;
pub mod forms;
pub mod http;
pub mod mail;
pub mod origin;
pub mod ratelimit;
pub mod render;
pub mod service;
pub mod settings;
pub mod token;
pub mod validate;
