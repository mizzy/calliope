import Foundation

public enum ServerError: Error, Equatable, Sendable {
    case invalidRequest
    case invalidResponse
    case remote(code: Int, message: String)
    case timeout
    case disconnected
}

public struct EmptyParams: Encodable, Sendable {
    public init() {}
}

public struct EmptyResult: Decodable, Sendable {}

enum JSONRPCCodec {
    static func encodeRequest<Params: Encodable>(id: Int, method: String, params: Params) throws -> Data {
        var data = try JSONEncoder().encode(Request(id: id, method: method, params: params))
        data.append(0x0A)
        return data
    }

    static func decodeResponse(_ line: Data) throws -> (id: Int, result: Result<Data, ServerError>) {
        guard let response = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
              !response.keys.contains("method"),
              let id = integer(response["id"]) else {
            throw ServerError.invalidResponse
        }
        guard response["jsonrpc"] as? String == "2.0",
              response.keys.contains("result") != response.keys.contains("error") else {
            return (id, .failure(.invalidResponse))
        }
        if let value = response["error"] {
            guard let error = value as? [String: Any],
                  let code = integer(error["code"]),
                  let message = error["message"] as? String else {
                return (id, .failure(.invalidResponse))
            }
            return (id, .failure(ServerError.remote(code: code, message: message)))
        }
        guard let result = response["result"],
              let data = try? JSONSerialization.data(withJSONObject: result, options: .fragmentsAllowed) else {
            return (id, .failure(.invalidResponse))
        }
        return (id, .success(data))
    }

    private static func integer(_ value: Any?) -> Int? {
        guard let number = value as? NSNumber,
              CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        return number as? Int
    }

    private struct Request<Params: Encodable>: Encodable {
        let jsonrpc = "2.0"
        let id: Int
        let method: String
        let params: Params
    }
}
