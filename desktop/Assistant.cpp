#include "Assistant.h"
#include "Workbench.h"

#include <QHostAddress>
#include <QJsonArray>
#include <QJsonDocument>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QTimer>
#include <utility>
#ifdef TRAMAVELO_USE_KEYCHAIN
#include <qt6keychain/keychain.h>
#endif

namespace {
constexpr qsizetype maxReply = 256 * 1024;
constexpr auto service = "dev.tramavelo.desktop.assistant";
}

Assistant::Assistant(Workbench &studio) : studio_(studio) {
    local_.setProxy(QNetworkProxy::NoProxy);
    connect(&studio_, &Workbench::changed, this, &Assistant::changed);
}

bool Assistant::requestActive() const { return !reply_.isNull(); }

bool Assistant::keychainAvailable() const {
#ifdef TRAMAVELO_USE_KEYCHAIN
    return true;
#else
    return false;
#endif
}

bool Assistant::isLoopback(const QUrl &url) {
    // Accept literal loopback addresses only. A hostname, even localhost, can
    // have a surprising resolver configuration; it is not proof of locality.
    QHostAddress host;
    return host.setAddress(url.host()) && host.isLoopback();
}

QUrl Assistant::checkedEndpoint(const QString &value) {
    const auto url = QUrl(value.trimmed(), QUrl::StrictMode);
    if (!url.isValid() || url.isRelative() || url.host().isEmpty() || url.authority().contains('@') ||
        url.hasQuery() || url.hasFragment() || url.path().isEmpty() || url.port() == 0 ||
        (url.scheme() != "https" && (url.scheme() != "http" || !isLoopback(url)))) return {};
    return url.adjusted(QUrl::NormalizePathSegments);
}

QString Assistant::recipient(const QString &endpoint) const {
    const auto url = checkedEndpoint(endpoint);
    return url.isEmpty() ? QString() : url.toString(QUrl::FullyEncoded);
}

QString Assistant::credentialId(const QUrl &url) {
    // Bind a stored key to the entire destination, not to a reusable slot or to
    // a provider display name. A change of URL requires a different key entry.
    return QStringLiteral("chat:") + url.toString(QUrl::FullyEncoded);
}

QString Assistant::context() const {
    if (!studio_.hasProject()) return {};
    return tr("Timeline: %1 × %2; %3 frames at %4 fps; %5 clips; audio track: %6; caption track: %7.")
        .arg(studio_.width()).arg(studio_.height()).arg(studio_.frames()).arg(studio_.fps()).arg(studio_.clips().size())
        .arg(studio_.hasAudio() ? tr("yes") : tr("no"), studio_.hasCaptions() ? tr("yes") : tr("no"));
}

void Assistant::report(const QString &status) {
    status_ = status;
    busy_ = false;
    emit changed();
}

void Assistant::storeKey(const QString &endpoint, const QString &token) {
    if (busy_) return;
    const auto url = checkedEndpoint(endpoint);
    if (url.isEmpty() || url.scheme() != "https" || token.isEmpty() || token.size() > 4096 ||
        token.contains('\r') || token.contains('\n') || token.contains(QChar::Null)) {
        report(tr("Enter an HTTPS endpoint and a valid API key."));
        return;
    }
#ifdef TRAMAVELO_USE_KEYCHAIN
    auto *job = new QKeychain::WritePasswordJob(service, this);
    job->setInsecureFallback(false);
    job->setKey(credentialId(url));
    job->setTextData(token);
    const auto id = ++generation_;
    connect(job, &QKeychain::Job::finished, this, [this, id](QKeychain::Job *j) {
        if (id == generation_) report(j->error() ? tr("The system credential store could not save that key.") : tr("Key saved to the system credential store."));
    });
    busy_ = true;
    status_.clear();
    emit changed();
    job->start();
#else
    report(tr("This build has no system credential store support."));
#endif
}

void Assistant::deleteKey(const QString &endpoint) {
    if (busy_) return;
    const auto url = checkedEndpoint(endpoint);
    if (url.isEmpty() || url.scheme() != "https") { report(tr("Enter the HTTPS endpoint used for that key.")); return; }
#ifdef TRAMAVELO_USE_KEYCHAIN
    auto *job = new QKeychain::DeletePasswordJob(service, this);
    job->setInsecureFallback(false);
    job->setKey(credentialId(url));
    const auto id = ++generation_;
    connect(job, &QKeychain::Job::finished, this, [this, id](QKeychain::Job *j) {
        if (id != generation_) return;
        report(j->error() && j->error() != QKeychain::EntryNotFound ? tr("The system credential store could not remove that key.") : tr("No key is saved for this endpoint."));
    });
    busy_ = true;
    status_.clear();
    emit changed();
    job->start();
#else
    report(tr("This build has no system credential store support."));
#endif
}

void Assistant::send(const QString &endpoint, const QString &model, const QString &message,
                     const QString &approvedContext, bool useStoredKey) {
    if (busy_) return;
    const auto url = checkedEndpoint(endpoint);
    if (url.isEmpty() || model.trimmed().isEmpty() || model.size() > 128 || message.trimmed().isEmpty() || message.size() > 8000) {
        report(tr("Enter a valid endpoint, model name and message.")); return;
    }
    if (!approvedContext.isEmpty() && approvedContext != context()) {
        report(tr("The timeline summary changed. Review it before sending.")); return;
    }
    // Never add paths, assets, caption text, files or previous messages. The
    // payload below contains only fields explicitly shown and approved in QML.
    QJsonArray messages;
    if (!approvedContext.isEmpty()) messages.append(QJsonObject{{"role", "user"}, {"content", approvedContext}});
    messages.append(QJsonObject{{"role", "user"}, {"content", message}});
    const QJsonObject payload{{"model", model.trimmed()}, {"messages", messages}, {"stream", false}};
    answer_.clear();
    if (!useStoredKey) { request(url, payload, {}); return; }
    if (url.scheme() != "https") { report(tr("Stored keys can only be sent to HTTPS endpoints.")); return; }
#ifdef TRAMAVELO_USE_KEYCHAIN
    auto *job = new QKeychain::ReadPasswordJob(service, this);
    job->setInsecureFallback(false);
    job->setKey(credentialId(url));
    const auto id = ++generation_;
    connect(job, &QKeychain::Job::finished, this, [this, id, url, payload](QKeychain::Job *j) {
        if (id != generation_) return;
        const auto token = static_cast<QKeychain::ReadPasswordJob *>(j)->binaryData();
        if (j->error() || token.isEmpty() || token.contains('\r') || token.contains('\n') || token.contains('\0')) {
            report(tr("No usable key was found in the system credential store for this endpoint.")); return;
        }
        request(url, payload, token);
    });
    busy_ = true;
    status_.clear();
    emit changed();
    job->start();
#else
    report(tr("This build has no system credential store support."));
#endif
}

void Assistant::request(const QUrl &url, const QJsonObject &payload, const QByteArray &token) {
    QNetworkRequest request(url);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::AuthenticationReuseAttribute, QNetworkRequest::Manual);
    request.setTransferTimeout(20000);
    request.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");
    if (!token.isEmpty()) request.setRawHeader("Authorization", "Bearer " + token);
    auto &manager = isLoopback(url) ? local_ : network_;
    auto *reply = manager.post(request, QJsonDocument(payload).toJson(QJsonDocument::Compact));
    reply->setReadBufferSize(maxReply + 1);
    reply_ = reply;
    QTimer::singleShot(25000, reply, [reply] { if (reply->isRunning()) reply->abort(); });
    incoming_.clear();
    busy_ = true;
    status_ = tr("Waiting for the selected endpoint…");
    emit changed();
    connect(reply, &QIODevice::readyRead, this, [this, reply] {
        if (reply_ != reply) return;
        incoming_.append(reply->read(maxReply + 1 - incoming_.size()));
        if (incoming_.size() > maxReply) reply->abort();
    });
    connect(reply, &QNetworkReply::finished, this, [this, reply] {
        reply->deleteLater();
        if (reply_ != reply) return;
        reply_ = nullptr;
        if (incoming_.size() <= maxReply) incoming_.append(reply->read(maxReply + 1 - incoming_.size()));
        const QByteArray data = std::exchange(incoming_, {});
        const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (data.size() > maxReply) { report(tr("The provider response exceeded the size limit.")); return; }
        if (code >= 300 && code < 400) { report(tr("The endpoint tried to redirect. No second request was sent.")); return; }
        if (code == 401 || code == 403) { report(tr("The endpoint rejected access. Check the model and saved key.")); return; }
        if (reply->error() != QNetworkReply::NoError || code < 200 || code >= 300) {
            report(tr("The endpoint did not return a successful response. Check the URL and model.")); return;
        }
        const auto choices = QJsonDocument::fromJson(data).object().value("choices").toArray();
        if (!choices.isEmpty()) answer_ = choices.first().toObject().value("message").toObject().value("content").toString().trimmed();
        report(answer_.isEmpty() ? tr("No compatible chat response was found.") : tr("Response received."));
    });
}

void Assistant::cancel() {
    ++generation_;
    if (reply_) { auto old = reply_; reply_ = nullptr; old->abort(); }
    incoming_.clear();
    if (busy_) report(tr("Request cancelled."));
}
