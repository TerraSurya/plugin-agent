import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.net.InetSocketAddress;

// Keep the JVM and JSON codec running for the whole stdio session.
public class Starter {
    static ProcessBuilder codec(String mode) {
        return new ProcessBuilder("jq", "--unbuffered", "-c", "--arg", "mode", mode,
                                  "-f", "protocol.jq");
    }

    // Local, stateless JSON POST example. Do not expose this development endpoint.
    static void handle(HttpExchange exchange) throws IOException {
        try (exchange) {
            if (!exchange.getRequestMethod().equals("POST") ||
                    exchange.getRequestHeaders().containsKey("Origin")) {
                exchange.sendResponseHeaders(403, -1);
                return;
            }
            byte[] body = exchange.getRequestBody().readNBytes(65537);
            if (body.length > 65536) {
                exchange.sendResponseHeaders(413, -1);
                return;
            }
            Process process = codec("mcp").redirectError(ProcessBuilder.Redirect.INHERIT).start();
            try (var input = process.getOutputStream()) {
                input.write(body);
            }
            byte[] response = process.getInputStream().readAllBytes();
            if (process.waitFor() != 0) {
                exchange.sendResponseHeaders(400, -1);
            } else if (response.length == 0) {
                exchange.sendResponseHeaders(202, -1);
            } else {
                exchange.getResponseHeaders().set("Content-Type", "application/json");
                exchange.sendResponseHeaders(200, response.length);
                exchange.getResponseBody().write(response);
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    public static void main(String[] args) throws Exception {
        switch (args[0]) {
            case "cli" -> System.out.println("starter");
            case "hook", "mcp" -> System.exit(codec(args[0]).inheritIO().start().waitFor());
            case "http" -> {
                var server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
                server.createContext("/mcp", Starter::handle);
                server.start();
                System.err.println("http://127.0.0.1:" + server.getAddress().getPort() + "/mcp");
            }
            default -> throw new IllegalArgumentException("expected cli, hook, mcp or http");
        }
    }
}
