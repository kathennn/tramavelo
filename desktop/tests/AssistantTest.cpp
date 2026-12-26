#include "Assistant.h"
#include "Workbench.h"

#include <QHostAddress>
#include <QJsonArray>
#include <QJsonDocument>
#include <QTcpServer>
#include <QTcpSocket>
#include <QSignalSpy>
#include <QTest>
#include <QUuid>
#ifdef TRAMAVELO_USE_KEYCHAIN
#include <qt6keychain/keychain.h>
#endif

namespace {
class Mock final : public QTcpServer {
public:
    Mock() {
        connect(this, &QTcpServer::newConnection, this, [this] {
            while (auto *socket = nextPendingConnection()) {
                ++connections;
                connect(socket, &QAbstractSocket::disconnected, socket, &QObject::deleteLater);
                auto consume = [this, socket] {
                    auto buffer = socket->property("requestBytes").toByteArray() + socket->readAll();
                    const auto end = buffer.indexOf("\r\n\r\n");
                    if (end < 0) { socket->setProperty("requestBytes", buffer); return; }
                    int length = 0;
                    for (const auto &line : buffer.first(end).split('\n')) {
                        if (line.toLower().startsWith("content-length:")) length = line.mid(15).trimmed().toInt();
                    }
                    if (buffer.size() < end + 4 + length) { socket->setProperty("requestBytes", buffer); return; }
                    capturedHeaders = buffer.first(end);
                    captured = QJsonDocument::fromJson(buffer.mid(end + 4, length)).object();
                    if (redirect) {
                        socket->write("HTTP/1.1 307 Temporary Redirect\r\nLocation: " + url().toUtf8() + "\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else {
                        const QByteArray body = oversized ? QByteArray(300 * 1024, 'x') : QByteArray(R"({"choices":[{"message":{"content":"Local test response."}}]})");
                        socket->write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: " + QByteArray::number(body.size()) + "\r\nConnection: close\r\n\r\n" + body);
                    }
                    socket->disconnectFromHost();
                };
                connect(socket, &QIODevice::readyRead, this, consume);
                consume();
            }
        });
    }
    QString url() const { return QString("http://127.0.0.1:%1/v1/chat/completions").arg(serverPort()); }
    int connections = 0;
    bool redirect = false, oversized = false;
    QByteArray capturedHeaders;
    QJsonObject captured;
};
}

class AssistantTest final : public QObject {
    Q_OBJECT
private slots:
    void checksDestination() {
        QVERIFY(Assistant::checkedEndpoint("http://127.0.0.1:11434/v1/chat/completions").isValid());
        QVERIFY(Assistant::checkedEndpoint("http://[::1]:11434/v1/chat/completions").isValid());
        QVERIFY(Assistant::checkedEndpoint("https://example.invalid/v1/chat/completions").isValid());
        for (const auto &url : {"http://localhost/v1/chat/completions", "http://192.168.1.4/v1/chat/completions",
                                "https://key@example.invalid/v1/chat/completions", "https://example.invalid/v1?key=hidden",
                                "https://example.invalid/v1#hidden", "file:///etc/passwd", "https://example.invalid"}) {
            QVERIFY2(Assistant::checkedEndpoint(QString::fromLatin1(url)).isEmpty(), url);
        }
    }
    void storesInAnIsolatedSystemKeychain() {
#ifndef TRAMAVELO_USE_KEYCHAIN
        QSKIP("QtKeychain is not in this build");
#else
        if (!qEnvironmentVariableIsSet("TRAMAVELO_TEST_ISOLATED_KEYCHAIN"))
            QSKIP("Requires an explicitly isolated test keychain");
        Workbench studio(true);
        Assistant assistant(studio);
        const auto endpoint = QString("https://example.invalid/v1/") + QUuid::createUuid().toString(QUuid::WithoutBraces);
        const QString fixture = "synthetic test value, not a credential";
        assistant.storeKey(endpoint, fixture);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 5000);
        QCOMPARE(assistant.status(), QString("Key saved to the system credential store."));
        const auto check = [&](bool present) {
            QKeychain::ReadPasswordJob read("dev.tramavelo.desktop.assistant");
            read.setKey("chat:" + endpoint);
            read.setInsecureFallback(false);
            read.setAutoDelete(false);
            QSignalSpy completed(&read, &QKeychain::Job::finished);
            read.start();
            if (completed.isEmpty()) QVERIFY(completed.wait(4000));
            if (present) {
                QCOMPARE(read.error(), QKeychain::NoError);
                QVERIFY(read.binaryData() == fixture.toUtf8());
            } else {
                QCOMPARE(read.error(), QKeychain::EntryNotFound);
            }
        };
        check(true);
        assistant.deleteKey(endpoint);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 5000);
        QCOMPARE(assistant.status(), QString("No key is saved for this endpoint."));
        check(false);
#endif
    }
    void compatibleLocalEndpoint() {
        const auto url = qEnvironmentVariable("TRAMAVELO_TEST_LOCAL_CHAT_URL");
        if (url.isEmpty()) QSKIP("Set a compatible local model endpoint for this integration check");
        const auto validated = Assistant::checkedEndpoint(url);
        QHostAddress host;
        QVERIFY(host.setAddress(validated.host()) && host.isLoopback());
        Workbench studio(true);
        Assistant assistant(studio);
        assistant.send(url, qEnvironmentVariable("TRAMAVELO_TEST_LOCAL_CHAT_MODEL", "tramavelo-test"),
                       "Write one short sentence about a blue beacon.", {}, false);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 20000);
        QVERIFY2(!assistant.answer().isEmpty(), qPrintable(assistant.status()));
    }
    void limitsDataAndDoesNotFollowRedirects() {
        Workbench studio(true);
        Assistant assistant(studio);
        Mock mock;
        QVERIFY(mock.listen(QHostAddress::LocalHost));
        QCOMPARE(mock.connections, 0);
        assistant.send(mock.url(), "local", "Question", "unapproved data", false);
        QVERIFY(!assistant.busy());
        QCOMPARE(mock.connections, 0);
        assistant.send(mock.url(), "local", "Question", {}, true);
        QVERIFY(!assistant.busy());
        QCOMPARE(mock.connections, 0);
        assistant.send(mock.url(), "local", "Question", {}, false);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 4000);
        QCOMPARE(assistant.answer(), QString("Local test response."));
        QCOMPARE(mock.connections, 1);
        QCOMPARE(mock.captured.value("model").toString(), QString("local"));
        const auto messages = mock.captured.value("messages").toArray();
        QCOMPARE(messages.size(), 1);
        QCOMPARE(messages.first().toObject().value("content").toString(), QString("Question"));
        QVERIFY(!mock.capturedHeaders.toLower().contains("authorization:"));
        QVERIFY(!mock.capturedHeaders.toLower().contains("cookie:"));
        mock.redirect = true;
        assistant.send(mock.url(), "local", "Second question", {}, false);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 4000);
        QCOMPARE(mock.connections, 2);
        QVERIFY(assistant.answer().isEmpty());
        QVERIFY(assistant.status().contains("redirect"));
        mock.redirect = false;
        mock.oversized = true;
        assistant.send(mock.url(), "local", "Third question", {}, false);
        QTRY_VERIFY_WITH_TIMEOUT(!assistant.busy(), 4000);
        QVERIFY(assistant.answer().isEmpty());
        QVERIFY(assistant.status().contains("size limit"));
    }
};
QTEST_GUILESS_MAIN(AssistantTest)
#include "AssistantTest.moc"
